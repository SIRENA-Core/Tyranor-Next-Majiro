use crate::{launch_settings, patch_select, profile, touch};
use engine::profile::GameProfile;
use engine::{EngineHost, PresentationConfig, Renderer, Vfs};
use jni::objects::{JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use shell::{Flow, GameSession};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use vm::host::Host as _;
use vm::host::{Input, PointerButton};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::android::activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::window::{Window, WindowId};

const STEP_BUDGET: usize = 1_000_000;
const BACK_DEDUP_WINDOW: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy)]
enum AndroidEvent {
    JavaBack,
}

static EVENT_LOOP_PROXY: OnceLock<Mutex<Option<EventLoopProxy<AndroidEvent>>>> = OnceLock::new();

fn proxy_slot() -> &'static Mutex<Option<EventLoopProxy<AndroidEvent>>> {
    EVENT_LOOP_PROXY.get_or_init(|| Mutex::new(None))
}

#[no_mangle]
pub extern "system" fn Java_com_tyranor_next_majiro_MajiroActivity_nativeOnBack(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Ok(guard) = proxy_slot().lock() {
        if let Some(proxy) = guard.as_ref() {
            let _ = proxy.send_event(AndroidEvent::JavaBack);
        }
    }
}

/// Java 侧 `MajiroActivity` 的 JNI 桥（字段与 `showError`/`consumeBack`/`finish` 约定）。
struct Java(AndroidApp);

impl Java {
    fn with<T>(
        &self,
        f: impl FnOnce(&mut jni::JNIEnv, JObject) -> jni::errors::Result<T>,
    ) -> jni::errors::Result<T> {
        let vm = unsafe { JavaVM::from_raw(self.0.vm_as_ptr().cast())? };
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(self.0.activity_as_ptr().cast()) };
        f(&mut env, activity)
    }

    fn field(&self, name: &str) -> Result<String, String> {
        self.with(|env, activity| {
            let value = env.get_field(activity, name, "Ljava/lang/String;")?.l()?;
            if value.is_null() {
                return Ok(String::new());
            }
            let text: String = env.get_string(&JString::from(value))?.into();
            Ok(text)
        })
        .map_err(|error| format!("failed to read Java field {name}: {error}"))
    }

    fn error(&self, message: &str) {
        log::error!("{message}");
        let _ = self.with(|env, activity| {
            let text = env.new_string(message)?;
            env.call_method(
                activity,
                "showError",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&text)],
            )?;
            Ok(())
        });
    }

    fn consume_back(&self) -> i32 {
        self.with(|env, activity| {
            Ok(env.call_method(activity, "consumeBack", "()I", &[])?.i()?)
        })
        .unwrap_or(0)
    }

    fn call(&self, name: &str) {
        let _ = self.with(|env, activity| {
            env.call_method(activity, name, "()V", &[])?;
            Ok(())
        });
    }
}

/// 启动阶段出错并弹出 Java AlertDialog 后，保持 `android_main` 存活直至用户关闭弹窗触发
/// `Activity.finish()` -> `MainEvent::Destroy`，防止 `android-activity` 立即调用
/// `ANativeActivity_finish` 杀掉弹窗所在进程。
fn wait_for_activity_destroy(android: &AndroidApp) {
    let mut destroyed = false;
    while !destroyed {
        android.poll_events(None, |event| {
            if let PollEvent::Main(main_event) = event {
                match main_event {
                    MainEvent::Destroy => destroyed = true,
                    MainEvent::InputAvailable => {
                        if let Ok(mut iter) = android.input_events_iter() {
                            while iter.next(|_| InputStatus::Unhandled) {}
                        }
                    }
                    _ => {}
                }
            }
        });
    }
}

struct App {
    java: Java,
    profile: GameProfile,
    host: Option<EngineHost>,
    presentation: PresentationConfig,
    window: Option<Arc<Window>>,
    session: Option<GameSession>,
    active: bool,
    pointer: (i32, i32),
    touch: touch::TouchTapSequencer,
    right_button_held_by_back: bool,
    pending_right_release: Option<(i32, i32)>,
    last_winit_back: Option<Instant>,
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(session) = &mut self.session {
            session.stop_audio();
        }
    }
}

impl App {
    fn send_input(&mut self, input: Input) {
        if let Some(session) = &mut self.session {
            session.on_input(input);
        }
    }

    fn send_inputs(&mut self, inputs: impl IntoIterator<Item = Input>) {
        for input in inputs {
            self.send_input(input);
        }
    }

    fn release_pending_back(&mut self) {
        self.right_button_held_by_back = false;
        if let Some((x, y)) = self.pending_right_release.take() {
            self.send_input(Input::PointerButton {
                button: PointerButton::Right,
                pressed: false,
                x,
                y,
            });
        }
    }

    fn logical_pointer(&self, position: (f64, f64)) -> (i32, i32) {
        let size = self
            .window
            .as_ref()
            .map(|window| window.inner_size())
            .unwrap_or_else(|| {
                PhysicalSize::new(self.profile.internal_w, self.profile.internal_h)
            });
        shell::window_to_logical(
            position,
            (size.width, size.height),
            self.profile.internal_w,
            self.profile.internal_h,
        )
    }

    fn resume(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let window = Arc::new(
            el.create_window(
                Window::default_attributes().with_title("Tyranor Next Majiro"),
            )
            .map_err(|error| format!("failed to create window: {error}"))?,
        );
        let mut size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            size = PhysicalSize::new(self.profile.internal_w, self.profile.internal_h);
        }
        if let Some(session) = &mut self.session {
            session.resume_surface(window.clone())?;
            session.resize(size.width, size.height);
            session.resume_audio();
        } else {
            let mut host = self
                .host
                .take()
                .ok_or_else(|| "engine host is no longer available".to_string())?;
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: wgpu::Backends::all(),
                backend_options: wgpu::BackendOptions::default(),
                flags: wgpu::InstanceFlags::default(),
                memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            });
            let surface = instance
                .create_surface(window.clone())
                .map_err(|error| format!("failed to create surface: {error}"))?;
            let mut renderer = Renderer::new_with_presentation_and_profile(
                &instance,
                surface,
                size,
                self.presentation.clone(),
                None,
                (self.profile.internal_w, self.profile.internal_h),
            );
            if let Some(frame) = host.take_render_frame() {
                renderer.submit_frame(frame);
            }
            self.session = Some(GameSession::bootstrap(
                host,
                renderer,
                &self.profile,
                STEP_BUDGET,
            ));
        }
        self.window = Some(window);
        self.active = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        el.set_control_flow(ControlFlow::Poll);
        Ok(())
    }
}

fn pointer_button(button: MouseButton) -> Option<PointerButton> {
    match button {
        MouseButton::Left => Some(PointerButton::Left),
        MouseButton::Right => Some(PointerButton::Right),
        MouseButton::Middle => Some(PointerButton::Middle),
        _ => None,
    }
}

impl ApplicationHandler<AndroidEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Err(error) = self.resume(el) {
            self.active = false;
            self.java.error(&format!("{error:#}"));
        }
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        self.active = false;
        let cancelled = self.touch.cancel_all();
        self.send_inputs(cancelled);
        self.release_pending_back();
        if let Some(session) = &mut self.session {
            session.suspend_audio();
            let _ = session.persist_and_quit();
            session.suspend_surface();
        }
        self.window = None;
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: AndroidEvent) {
        match event {
            AndroidEvent::JavaBack => {
                el.set_control_flow(ControlFlow::Poll);
            }
        }
    }

    fn window_event(
        &mut self,
        el: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::RedrawRequested => {
                if self.active {
                    if let Some(session) = &mut self.session {
                        session.draw();
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(session) = &mut self.session {
                    session.resize(size.width, size.height);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::CloseRequested => {
                if let Some(session) = &mut self.session {
                    session.stop_audio();
                    if !session.persist_and_quit() {
                        log::warn!("[SAVE] failed to persist system state on window close");
                    }
                }
                self.java.call("finish");
                el.exit();
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    let cancelled = self.touch.cancel_all();
                    self.send_inputs(cancelled);
                    self.release_pending_back();
                }
                self.send_input(Input::Focused(focused));
                el.set_control_flow(ControlFlow::Poll);
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if event.repeat || is_synthetic {
                    return;
                }
                if touch::is_android_back_or_menu(event.physical_key, &event.logical_key) {
                    self.last_winit_back = Some(Instant::now());
                    let pressed = event.state == ElementState::Pressed;
                    let (x, y) = self.pointer;
                    if pressed {
                        log::info!(
                            "[INPUT] android back/menu pressed via winit -> right click at ({x},{y})"
                        );
                        self.right_button_held_by_back = true;
                        self.pending_right_release = None;
                        self.send_input(Input::PointerButton {
                            button: PointerButton::Right,
                            pressed: true,
                            x,
                            y,
                        });
                    } else if self.right_button_held_by_back {
                        // Down 与 Up 在同一轮事件到达：延迟 1 帧释放，确保 VM 观测到按住态与边沿。
                        self.pending_right_release = Some((x, y));
                    } else {
                        self.send_input(Input::PointerButton {
                            button: PointerButton::Right,
                            pressed: false,
                            x,
                            y,
                        });
                    }
                    el.set_control_flow(ControlFlow::Poll);
                    return;
                }
                let Some(virtual_key) =
                    platform_desktop::input::physical_key_to_vk(event.physical_key)
                else {
                    return;
                };
                let pressed = event.state == ElementState::Pressed;
                self.send_input(Input::Key {
                    virtual_key,
                    pressed,
                });
                el.set_control_flow(ControlFlow::Poll);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(virtual_key) = platform_desktop::input::mouse_wheel_to_vk(&delta)
                {
                    self.send_input(Input::Wheel {
                        up: virtual_key == 0x21,
                    });
                    el.set_control_flow(ControlFlow::Poll);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = self.logical_pointer((position.x, position.y));
                self.pointer = (x, y);
                self.send_input(Input::PointerMove { x, y });
                el.set_control_flow(ControlFlow::Poll);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = pointer_button(button) else {
                    return;
                };
                let (x, y) = self.pointer;
                self.send_input(Input::PointerButton {
                    button,
                    pressed: state == ElementState::Pressed,
                    x,
                    y,
                });
                el.set_control_flow(ControlFlow::Poll);
            }
            WindowEvent::Touch(touch_ev) => {
                let (x, y) = self.logical_pointer((touch_ev.location.x, touch_ev.location.y));
                let poll_gen = self
                    .session
                    .as_ref()
                    .map_or(0, GameSession::pointer_poll_generation);
                let inputs = match touch_ev.phase {
                    TouchPhase::Started => {
                        self.touch.on_start(touch_ev.id, (x, y), Instant::now(), poll_gen)
                    }
                    TouchPhase::Moved => self.touch.on_move(touch_ev.id, (x, y)),
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        self.touch.on_end(touch_ev.id, (x, y))
                    }
                };
                if !inputs.is_empty() || matches!(touch_ev.phase, TouchPhase::Started | TouchPhase::Moved) {
                    self.pointer = (x, y);
                }
                self.send_inputs(inputs);
                el.set_control_flow(ControlFlow::Poll);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if !self.active {
            return;
        }
        let Some(session) = &mut self.session else {
            return;
        };
        if self.java.consume_back() == 1 {
            let duplicate = self
                .last_winit_back
                .is_some_and(|last| last.elapsed() < BACK_DEDUP_WINDOW);
            if duplicate {
                log::info!("[INPUT] skipped duplicate Java back within dedup window");
            } else {
                let (x, y) = self.pointer;
                log::info!(
                    "[INPUT] android back via Java fallback -> right click at ({x},{y})"
                );
                session.on_input(Input::PointerButton {
                    button: PointerButton::Right,
                    pressed: true,
                    x,
                    y,
                });
                self.right_button_held_by_back = true;
                self.pending_right_release = Some((x, y));
            }
        }
        if !self.right_button_held_by_back {
            if let Some((rx, ry)) = self.pending_right_release.take() {
                session.on_input(Input::PointerButton {
                    button: PointerButton::Right,
                    pressed: false,
                    x: rx,
                    y: ry,
                });
            }
        }
        self.right_button_held_by_back = false;

        let now = Instant::now();
        let hover_pending = self
            .touch
            .pending_hover_pos()
            .is_some_and(|(x, y)| session.hotspot_hover_pending_at(x, y));
        let poll_gen_before = session.pointer_poll_generation();
        for input in self.touch.before_frame(hover_pending, poll_gen_before, now) {
            session.on_input(input);
        }

        let outcome = session.on_frame();
        if outcome.exit {
            session.stop_audio();
            self.java.call("finish");
            el.exit();
            return;
        }
        if outcome.present_submitted {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let next_hover_pending = self
            .touch
            .pending_hover_pos()
            .is_some_and(|(x, y)| session.hotspot_hover_pending_at(x, y));
        let next_poll_gen = session.pointer_poll_generation();
        if self.touch.needs_immediate_poll(next_hover_pending, next_poll_gen)
            || self.pending_right_release.is_some()
        {
            el.set_control_flow(ControlFlow::Poll);
        } else {
            let mut flow = match outcome.flow {
                Flow::Poll => ControlFlow::Poll,
                Flow::Wait => ControlFlow::Wait,
                Flow::WaitUntilMicros(micros) => ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_micros(micros),
                ),
            };
            if let Some(deadline) = self.touch.hover_wait_deadline(next_hover_pending) {
                let capped = deadline.min(Instant::now() + Duration::from_millis(16));
                flow = match flow {
                    ControlFlow::Poll => ControlFlow::Poll,
                    ControlFlow::Wait => ControlFlow::WaitUntil(capped),
                    ControlFlow::WaitUntil(existing) => ControlFlow::WaitUntil(existing.min(capped)),
                };
            }
            el.set_control_flow(flow);
        }
    }
}

// android-activity 0.6 以 `extern "Rust" { pub fn android_main(app: AndroidApp); }` 调用入口，
// 因此这里必须是 Rust ABI（`extern "C"` 会触发 improper_ctypes_definitions 且与调用约定不一致）。
#[no_mangle]
pub fn android_main(android: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("TYN-Majiro"),
    );
    platform_desktop::audio::install();
    let dialogs = Java(android.clone());
    engine::platform_services::install_dialog_handler(Box::new(move |request| {
        use engine::platform_services::{DialogAnswer, DialogButton};
        let buttons = (request.flags & 15) as i32;
        let accepted = dialogs.with(|env, activity| {
            env.with_local_frame(6, |env| {
                let title = env.new_string(&request.title)?;
                let message = env.new_string(&request.text)?;
                env.call_method(activity, "confirmGame", "(Ljava/lang/String;Ljava/lang/String;I)Z",
                    &[JValue::Object(&title), JValue::Object(&message), JValue::Int(buttons)])?.z()
            })
        }).unwrap_or(false);
        DialogAnswer::new(match (buttons, accepted) {
            (4, true) => DialogButton::Yes,
            (4, false) => DialogButton::No,
            (5, true) => DialogButton::Retry,
            (_, true) | (0, _) => DialogButton::Ok,
            _ => DialogButton::Cancel,
        })
    }));
    let clock = Java(android.clone());
    engine::platform_services::install_save_time_formatter(Box::new(move |time| {
        let millis = i64::try_from(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()).ok()?;
        clock.with(|env, activity| {
            env.with_local_frame(4, |env| {
                let value = env.call_method(activity, "formatSaveTime", "(J)Ljava/lang/String;", &[JValue::Long(millis)])?.l()?;
                let text: String = env.get_string(&JString::from(value))?.into();
                Ok(text)
            })
        }).ok()
    }));
    let android_for_error = android.clone();
    let java = Java(android.clone());
    let result = (|| -> Result<(), String> {
        let root = PathBuf::from(java.field("gameDir")?);
        let save_dir = PathBuf::from(java.field("saveDir")?);
        let sidecar_dir_raw = java.field("sidecarDir").unwrap_or_default();
        let sidecar_dir = (!sidecar_dir_raw.trim().is_empty())
            .then(|| PathBuf::from(sidecar_dir_raw.trim()));
        let settings = launch_settings::parse(
            &java.field("settingsJson")?,
            &java.field("language")?,
        );
        let language = settings.game_language();
        let profile_value = java.field("gameProfile")?;
        let started = Instant::now();
        let mut char_restore = None;
        let (patch, overlay, source) = match patch_select::select(&root, language)? {
            patch_select::Source::Original => (None, None, "original"),
            patch_select::Source::Patch(patch) => (Some(patch), None, "patch.toml"),
            patch_select::Source::Installed(mut overlay) => {
                overlay.on_script = Some(|name, paired| {
                    log::info!("[SCRIPT] {name:?} paired={paired}");
                });
                (None, Some(overlay), "installed")
            }
            patch_select::Source::CharTable(restore) => {
                log::info!("[PATCH] char table entries={}", restore.len());
                char_restore = Some(restore);
                (None, None, "char-table")
            }
        };
        log::info!("[PATCH] source={source} selection_ms={}", started.elapsed().as_millis());
        let game_profile =
            profile::resolve_with_overlay(&profile_value, &root, &save_dir, overlay.as_ref());
        let font_path = java.field("fontPath")?;
        let font = (!font_path.trim().is_empty())
            .then(|| PathBuf::from(font_path.trim()));
        let jp_font_path = java.field("jpFontPath").unwrap_or_default();
        let jp_font = (!jp_font_path.trim().is_empty())
            .then(|| PathBuf::from(jp_font_path.trim()));
        let presentation = patch
            .as_ref()
            .map(|patch| patch.presentation())
            .unwrap_or_default();
        if let Some(patch) = patch.as_ref() {
            log::info!(
                "[PATCH] mounted {:?} locale={:?} scale={} images={} ir={} files={} root={}",
                patch.id(),
                patch.locale(),
                presentation.scale,
                patch.image_count(),
                patch.ir_script_count(),
                patch.file_count(),
                patch.root().display(),
            );
        }
        let mut vfs = Vfs::new(&root, &root).with_base_path(root.clone());
        vfs.overlay = overlay.map(Box::new);
        if let Some(priority) = game_profile.arc_priority {
            vfs = vfs.with_arc_priority(priority);
        }
        log::info!(
            "[PATHS] assets={} saves={} profile={} canvas={}x{} gen={} patch={} language={}",
            root.display(),
            save_dir.display(),
            game_profile.bin_name,
            game_profile.internal_w,
            game_profile.internal_h,
            game_profile.save_generation(),
            patch
                .as_ref()
                .map(|patch| patch.root().display().to_string())
                .unwrap_or_else(|| "<none>".to_owned()),
            language.as_str(),
        );
        let initial_script = if matches!(source, "installed" | "char-table")
            || patch.as_ref().is_some_and(|p| {
                p.locale()
                    .is_some_and(|loc| loc.trim().to_ascii_lowercase().starts_with("zh"))
            })
        {
            engine::text::FontScript::SimplifiedChinese
        } else {
            engine::text::FontScript::Japanese
        };
        let mut host = EngineHost::with_profile_and_script_fonts(
            vfs,
            font.as_deref(),
            jp_font.as_deref(),
            initial_script,
            patch,
            &game_profile,
        )?;
        log::info!("[PATCH] host_ready_ms={}", started.elapsed().as_millis());
        if let Some(restore) = char_restore {
            host.set_char_restore(restore);
        }
        host.set_save_dir(save_dir.clone());
        if let Some(dir) = sidecar_dir {
            host.set_sidecar_dir(dir);
        }
        let (bgm, voice, se) = settings.master_volumes();
        if let Some(value) = bgm {
            host.set_music_master_volume(value);
        }
        if let Some(value) = voice {
            host.set_voice_master_volume(value);
        }
        if let Some(value) = se {
            host.set_sound_master_volume(value);
        }
        let mut builder = EventLoop::<AndroidEvent>::with_user_event();
        builder.with_android_app(android);
        let el = builder
            .build()
            .map_err(|error| format!("failed to build event loop: {error}"))?;
        if let Ok(mut guard) = proxy_slot().lock() {
            *guard = Some(el.create_proxy());
        }
        el.set_control_flow(ControlFlow::Wait);
        let mut app = App {
            java: Java(java.0.clone()),
            profile: game_profile,
            host: Some(host),
            presentation,
            window: None,
            session: None,
            active: false,
            pointer: (0, 0),
            touch: touch::TouchTapSequencer::new(),
            right_button_held_by_back: false,
            pending_right_release: None,
            last_winit_back: None,
        };
        let run_result = el
            .run_app(&mut app)
            .map_err(|error| format!("event loop failed: {error}"));
        if let Ok(mut guard) = proxy_slot().lock() {
            *guard = None;
        }
        run_result
    })();
    if let Err(error) = result {
        java.error(&format!("{error:#}"));
        wait_for_activity_destroy(&android_for_error);
    }
}
