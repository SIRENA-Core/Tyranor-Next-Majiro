use crate::{launch_settings, patch_select, profile};
use engine::profile::GameProfile;
use engine::{EngineHost, PresentationConfig, Renderer, Vfs};
use jni::objects::{JObject, JString, JValue};
use jni::JavaVM;
use shell::{Flow, GameSession};
use std::path::PathBuf;
use std::sync::Arc;
use vm::host::Host as _;
use vm::host::{Input, PointerButton};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::window::{Window, WindowId};

const STEP_BUDGET: usize = 1_000_000;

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

struct App {
    java: Java,
    profile: &'static GameProfile,
    host: Option<EngineHost>,
    presentation: PresentationConfig,
    window: Option<Arc<Window>>,
    session: Option<GameSession>,
    active: bool,
    pointer: (i32, i32),
    active_touch: Option<u64>,
}

impl App {
    fn send_input(&mut self, input: Input) {
        if let Some(session) = &mut self.session {
            session.on_input(input);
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
                self.profile,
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

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Err(error) = self.resume(el) {
            self.active = false;
            self.java.error(&format!("{error:#}"));
        }
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        self.active = false;
        self.active_touch = None;
        if let Some(session) = &mut self.session {
            let _ = session.persist_and_quit();
            session.suspend_surface();
        }
        self.window = None;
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
                    if !session.persist_and_quit() {
                        log::warn!("[SAVE] failed to persist system state on window close");
                    }
                }
                self.java.call("finish");
                el.exit();
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.active_touch = None;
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
            WindowEvent::Touch(touch) => {
                let (x, y) = self.logical_pointer((touch.location.x, touch.location.y));
                match touch.phase {
                    TouchPhase::Started => {
                        if self.active_touch.is_some() {
                            return;
                        }
                        self.active_touch = Some(touch.id);
                        self.pointer = (x, y);
                        self.send_input(Input::PointerMove { x, y });
                        self.send_input(Input::PointerButton {
                            button: PointerButton::Left,
                            pressed: true,
                            x,
                            y,
                        });
                    }
                    TouchPhase::Moved => {
                        if self.active_touch != Some(touch.id) {
                            return;
                        }
                        self.pointer = (x, y);
                        self.send_input(Input::PointerMove { x, y });
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        if self.active_touch != Some(touch.id) {
                            return;
                        }
                        self.active_touch = None;
                        self.pointer = (x, y);
                        self.send_input(Input::PointerButton {
                            button: PointerButton::Left,
                            pressed: false,
                            x,
                            y,
                        });
                    }
                }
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
            let (x, y) = self.pointer;
            for pressed in [true, false] {
                session.on_input(Input::PointerButton {
                    button: PointerButton::Right,
                    pressed,
                    x,
                    y,
                });
            }
        }
        let outcome = session.on_frame();
        if outcome.exit {
            self.java.call("finish");
            el.exit();
            return;
        }
        if outcome.present_submitted {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        el.set_control_flow(match outcome.flow {
            Flow::Poll => ControlFlow::Poll,
            Flow::Wait => ControlFlow::Wait,
            Flow::WaitUntilMicros(micros) => ControlFlow::WaitUntil(
                std::time::Instant::now()
                    + std::time::Duration::from_micros(micros),
            ),
        });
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
    let java = Java(android.clone());
    let result = (|| -> Result<(), String> {
        let root = PathBuf::from(java.field("gameDir")?);
        let save_dir = PathBuf::from(java.field("saveDir")?);
        let settings = launch_settings::parse(
            &java.field("settingsJson")?,
            &java.field("language")?,
        );
        let language = settings.game_language();
        let profile_value = java.field("gameProfile")?;
        let game_profile =
            profile::resolve_game_profile(&profile_value, &root, &save_dir);
        let patch = patch_select::select_patch(&root, language)?;
        let font_path = java.field("fontPath")?;
        let font = (!font_path.trim().is_empty())
            .then(|| PathBuf::from(font_path.trim()));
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
        if let Some(priority) = game_profile.arc_priority {
            vfs = vfs.with_arc_priority(priority);
        }
        log::info!(
            "[PATHS] assets={} saves={} profile={} patch={} language={}",
            root.display(),
            save_dir.display(),
            game_profile.bin_name,
            patch
                .as_ref()
                .map(|patch| patch.root().display().to_string())
                .unwrap_or_else(|| "<none>".to_owned()),
            language.as_str(),
        );
        let mut host =
            EngineHost::with_profile(vfs, font.as_deref(), patch, game_profile)?;
        host.set_save_dir(save_dir.clone());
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
        let mut builder = EventLoop::builder();
        builder.with_android_app(android);
        let el = builder
            .build()
            .map_err(|error| format!("failed to build event loop: {error}"))?;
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
            active_touch: None,
        };
        el.run_app(&mut app)
            .map_err(|error| format!("event loop failed: {error}"))?;
        Ok(())
    })();
    if let Err(error) = result {
        java.error(&format!("{error:#}"));
    }
}
