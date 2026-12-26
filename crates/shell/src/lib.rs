use engine::profile::GameProfile;
use engine::{EngineBoot, EngineHost, RenderFrame, RuntimeCpuTimings};
pub mod profile;
mod checkpoint;
#[cfg(feature = "renderer")]
mod window;
#[cfg(feature = "renderer")]
pub use window::GameSession;
use formats::crypto::crc32;
use vm::host::Host;
use vm::{SchedSignal, Vm};
fn vm_controls_from_profile(controls: &engine::EngineControls) -> vm::controls::VmControls {
    use engine::engine_controls::{IntegerParse, StringCase};
    vm::controls::VmControls {
        string_case: match controls.string_case {
            StringCase::Cp932 => vm::controls::StringCase::Cp932,
            StringCase::LatinFullwidth => vm::controls::StringCase::LatinFullwidth,
        },
        string_search_case_sensitive: controls.string_search_case_sensitive,
        empty_search_absent: controls.empty_search_absent,
        integer_parse: match controls.integer_parse {
            IntegerParse::Wrap32 => vm::controls::IntegerParse::Wrap32,
            IntegerParse::Saturate32 => vm::controls::IntegerParse::Saturate32,
        },
        minmax_arguments: controls.minmax_arguments,
        ultra_fast_mode_available: controls.ultra_fast_mode_available,
        ultra_disable_returns_previous: controls.ultra_disable_returns_previous,
    }
}
macro_rules! eprintln {
    ($($arg:tt)*) => {
        engine::diag::emit_log(format_args!($($arg)*))
    };
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootPhase {
    Init,
    HotReset,
    Game,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Poll,
    Wait,
    WaitUntilMicros(u64),
}
const SYSTEM_PERSIST_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
#[derive(Debug, Clone, Copy, Default)]
struct SystemPersistGate {
    last_attempt: Option<engine::Instant>,
}
impl SystemPersistGate {
    fn armed_now() -> Self {
        Self {
            last_attempt: Some(engine::Instant::now()),
        }
    }
    fn due(&self, now: engine::Instant) -> bool {
        match self.last_attempt {
            Some(last) => {
                now.saturating_duration_since(last) >= SYSTEM_PERSIST_INTERVAL
            }
            None => true,
        }
    }
    fn record(&mut self, now: engine::Instant) {
        self.last_attempt = Some(now);
    }
}
#[derive(Debug)]
pub struct FrameOutcome {
    pub present_submitted: bool,
    pub exit: bool,
    pub flow: Flow,
    pub cursor_warp: Option<(i32, i32)>,
    pub cursor_visible: Option<bool>,
    pub fullscreen: Option<bool>,
}
pub struct CoreSession {
    vm: Box<Vm>,
    host: Box<EngineHost>,
    profile: GameProfile,
    step_budget: usize,
    boot_phase: BootPhase,
    start_script_idx: usize,
    start_main_offset: usize,
    diag_ticks: u64,
    post_load_refresh_pending: bool,
    system_persist: SystemPersistGate,
    loop_diag: LoopDiagnostics,
}
impl CoreSession {
    pub fn bootstrap(
        mut host: EngineHost,
        profile: &GameProfile,
        step_budget: usize,
    ) -> Result<Self, String> {
        if step_budget == 0 {
            return Err("step budget must be positive".into());
        }
        let mut vm = Vm::new();
        vm.set_controls(vm_controls_from_profile(&profile.controls));
        EngineBoot::init(&mut vm, Some(host.save_store().as_ref()));
        if sync_title_extra_unlock(&mut vm, profile) {
            eprintln!("[BOOT] restored persistent title Extra unlock state");
        }
        for preload in profile.preload_scripts {
            let loaded = host
                .load_script(preload)
                .ok_or_else(|| format!("missing preload {preload}.mjo"))?;
            let idx = vm.load_resolved_script(loaded);
            eprintln!("[BOOT] preloaded {} → script_idx={}", preload, idx);
        }
        let start = host
            .load_script(profile.entry_script)
            .ok_or_else(|| format!("missing entry {}.mjo", profile.entry_script))?;
        let init_hash = crc32(profile.entry_label.as_bytes());
        let init_offset = start
            .entries
            .iter()
            .find(|(name_hash, _)| *name_hash == init_hash)
            .map(|(_, offset)| *offset as usize)
            .unwrap_or(0);
        let start_main_offset = start.main_offset as usize;
        let start_idx = vm.load_resolved_script(start);
        eprintln!(
            "[BOOT] {}.mjo {} at offset 0x{:X}", profile.entry_script, profile
            .entry_label, init_offset
        );
        vm.push_frame(start_idx, init_offset, profile.entry_label)
            .map_err(|e| e.to_string())?;
        vm.set_schedule_wall_slice(Some(std::time::Duration::from_millis(8)));
        eprintln!("[BOOT] start.mjo main entry at offset 0x{:X}", start_main_offset);
        Ok(Self {
            vm: Box::new(vm),
            host: Box::new(host),
            profile: *profile,
            step_budget,
            boot_phase: BootPhase::Init,
            start_script_idx: start_idx,
            start_main_offset,
            diag_ticks: 0,
            post_load_refresh_pending: false,
            system_persist: SystemPersistGate::armed_now(),
            loop_diag: LoopDiagnostics::new(),
        })
    }
    pub fn dialogue(&self) -> Option<&engine::host::Dialogue> {
        self.host.dialogue()
    }
    /// Refresh only the last presentation. Does not schedule the VM.
    pub fn dialogue_frame(&mut self, text: Option<&str>, rgba: bool)
        -> Option<(RenderFrame, Option<std::sync::Arc<Vec<u8>>>)> {
        self.host.dialogue_frame(text, rgba)
    }
    pub fn presented_pixels(&self) -> Option<std::sync::Arc<Vec<u8>>> {
        self.host.presented_pixels()
    }
    pub fn on_input(&mut self, input: vm::host::Input) {
        self.vm.resume_with_input(input, self.host.as_mut());
    }
    pub fn pointer_client_position(&self) -> (i32, i32) {
        self.host.pointer_client_position()
    }
    pub fn hotspot_hover_pending_at(&self, x: i32, y: i32) -> bool {
        self.host.hotspot_hover_pending_at(x, y)
    }
    pub fn pointer_poll_generation(&self) -> u64 {
        self.host.pointer_poll_generation()
    }
    /// 不创建窗口或设备。外部时钟模式仅使用指令预算，避免机器负载改变调度边界。
    pub fn advance(&mut self, elapsed: std::time::Duration) -> Result<(FrameOutcome, Option<RenderFrame>), String> {
        self.host.set_active_time(elapsed);
        self.vm.set_schedule_wall_slice(None);
        let mut frame = None;
        let outcome = self.drive(|value, _| frame = Some(value), true)?;
        Ok((outcome, frame))
    }
    fn drive(&mut self, mut submit: impl FnMut(RenderFrame, RuntimeCpuTimings), strict: bool) -> Result<FrameOutcome, String> {
        let budget = self.step_budget;
        let phase = self.boot_phase;
        let start_idx = self.start_script_idx;
        let main_off = self.start_main_offset;
        let mut next_flow = Flow::Wait;
        let mut publish_frame = true;
        let mut consume_scheduler_input_boundary = false;
        let mut scheduler_waiting = false;
        let mut runtime_cpu = RuntimeCpuTimings::default();
        let post_load_refresh_due = self.post_load_refresh_pending;
        self.loop_diag.about_to_wait = self.loop_diag.about_to_wait.wrapping_add(1);
        const MAX_NO_PRESENT_DRAIN_PASSES: usize = 4096;
        let mut no_present_drain_passes = 0usize;
        let mut no_present_input_quiescent = false;
        let schedule_signal = loop {
            let schedule_started = engine::Instant::now();
            let signal = self.vm.schedule(self.host.as_mut(), budget);
            let schedule_us = schedule_started.elapsed().as_micros();
            runtime_cpu.schedule_us = runtime_cpu.schedule_us.wrapping_add(schedule_us);
            self.loop_diag.schedule_us = self
                .loop_diag
                .schedule_us
                .wrapping_add(schedule_us);
            if vm::frame_probe_enabled() {
                vm::text_trace!(
                    "[FRAME-PROBE] TICK tick={} drain={} signal={signal:?} vm={} host={}",
                    self.loop_diag.about_to_wait, no_present_drain_passes, self.vm
                    .frame_probe_summary(), self.host.frame_probe_summary()
                );
            }
            if !matches!(& signal, Ok(SchedSignal::WaitingNoPresent)) {
                break signal;
            }
            self.loop_diag.signals[1] = self.loop_diag.signals[1].wrapping_add(1);
            no_present_drain_passes += 1;
            if no_present_drain_passes >= MAX_NO_PRESENT_DRAIN_PASSES {
                if engine::diag_log_enabled() {
                    eprintln!(
                        "[SCHED] no-present drain guard reached after {} passes",
                        no_present_drain_passes
                    );
                }
                break signal;
            }
            if !no_present_input_quiescent {
                no_present_input_quiescent = !self
                    .vm
                    .consume_scheduler_input_boundary(self.host.as_mut());
            }
        };
        match schedule_signal {
            Ok(SchedSignal::Waiting) => {
                scheduler_waiting = true;
                self.loop_diag.signals[0] = self.loop_diag.signals[0].wrapping_add(1);
                consume_scheduler_input_boundary = true;
                self.diag_ticks = self.diag_ticks.wrapping_add(1);
                if engine::diag_log_enabled() && self.diag_ticks.is_multiple_of(300) {
                    eprintln!(
                        "[SCHED] phase={:?} ctx=0x{:08X} script={:?} ip={:?} depth={} label={:?}",
                        phase, self.vm.current_function_id(), self.vm
                        .current_script_idx(), self.vm.current_ip(), self.vm
                        .frame_depth(), self.vm.current_label()
                    );
                }
                next_flow = match self.vm.next_wake_delay_ms(self.host.get_timestamp()) {
                    Some(delay_ms) => {
                        Flow::WaitUntilMicros(delay_ms.saturating_mul(1_000))
                    }
                    None => Flow::Wait,
                };
            }
            Ok(SchedSignal::WaitingNoPresent) => {
                consume_scheduler_input_boundary = true;
                publish_frame = false;
                next_flow = Flow::Poll;
            }
            Ok(SchedSignal::LoadRequested) => {
                self.loop_diag.signals[5] = self.loop_diag.signals[5].wrapping_add(1);
                publish_frame = false;
                match self.vm.apply_pending_save_restore(self.host.as_mut()) {
                    Ok(true) => {
                        eprintln!("[SAVE] restore boundary complete");
                        self.post_load_refresh_pending = true;
                        self.system_persist.record(engine::Instant::now());
                        next_flow = Flow::Poll;
                    }
                    Ok(false) => {
                        eprintln!("[SAVE] restore boundary had no pending slot");
                        next_flow = Flow::Poll;
                    }
                    Err(error) => {
                        if strict { return Err(error.to_string()); }
                        eprintln!("[SAVE] restore failed: {}", error);
                        next_flow = Flow::Wait;
                    }
                }
            }
            Ok(SchedSignal::QuitRequested) => {
                self.loop_diag.signals[6] = self.loop_diag.signals[6].wrapping_add(1);
                let _ = self.host.take_exit_requested();
                let persisted = self.vm.persist_system_state(self.host.as_mut());
                if !persisted {
                    eprintln!("[SAVE] failed to persist system state on scripted exit");
                }
                return Ok(FrameOutcome {
                    present_submitted: false,
                    exit: true,
                    flow: Flow::Wait,
                    cursor_warp: None,
                    cursor_visible: None,
                    fullscreen: None,
                });
            }
            Ok(SchedSignal::BudgetExhausted) => {
                self.loop_diag.signals[2] = self.loop_diag.signals[2].wrapping_add(1);
                publish_frame = false;
                eprintln!(
                    "[SCHED] budget exhausted (safety valve) — this indicates a missed wait boundary"
                );
                next_flow = Flow::Poll;
            }
            Ok(SchedSignal::TimeSliced) => {
                self.loop_diag.signals[7] = self.loop_diag.signals[7].wrapping_add(1);
                consume_scheduler_input_boundary = true;
                next_flow = Flow::Poll;
            }
            Ok(SchedSignal::RootExited) => {
                self.loop_diag.signals[3] = self.loop_diag.signals[3].wrapping_add(1);
                eprintln!("[VM] root frame exited (phase={:?})", phase);
                if phase == BootPhase::Init {
                    self.host.pin_scene_resources();
                    self.vm.pin_host_funcs();
                    match self
                        .vm
                        .start_scene(start_idx, main_off, "$main@GLOBAL")
                        .and_then(|()| invoke_hot_reset(
                            self.vm.as_mut(),
                            &self.profile,
                            0,
                            0,
                        ))
                    {
                        Ok(n) => {
                            self.boot_phase = BootPhase::Game;
                            eprintln!(
                                "[BOOT] init complete → main entry pushed at 0x{:X}; HOT_RESET scheduled {} callbacks",
                                main_off, n
                            );
                        }
                        Err(e) => {
                            if strict { return Err(e.to_string()); }
                            eprintln!(
                                "[BOOT] main push / HOT_RESET bridge failed: {}", e
                            )
                        }
                    }
                    next_flow = Flow::Poll;
                } else if phase == BootPhase::HotReset {
                    eprintln!(
                        "[BOOT] HOT_RESET root callbacks complete; draining spawned contexts"
                    );
                    next_flow = Flow::Poll;
                } else {
                    vm::text_trace!(
                        "[SCENE-CYCLE] RootExited in Game phase -> begin_outer_scene_cycle"
                    );
                    match begin_outer_scene_cycle(
                        self.vm.as_mut(),
                        self.host.as_mut(),
                        &self.profile,
                        start_idx,
                        main_off,
                    ) {
                        Ok((retired, scheduled)) => {
                            self.boot_phase = BootPhase::Game;
                            eprintln!(
                                "[BOOT] root scene cycle -> HOT_RESET scheduled {} callbacks; retired {} transient callbacks; main entry re-pushed at 0x{:X}",
                                scheduled, retired, main_off
                            );
                            next_flow = Flow::Poll;
                        }
                        Err(e) => {
                            if strict { return Err(e.to_string()); }
                            eprintln!("[BOOT] outer scene-cycle reset failed: {}", e);
                            next_flow = Flow::Wait;
                        }
                    }
                }
            }
            Ok(SchedSignal::Terminated) => {
                self.loop_diag.signals[4] = self.loop_diag.signals[4].wrapping_add(1);
                if phase == BootPhase::HotReset {
                    eprintln!(
                        "[BOOT] HOT_RESET complete → starting start.mjo main sequence"
                    );
                    match self.vm.start_scene(start_idx, main_off, "$main@GLOBAL") {
                        Ok(()) => {
                            self.boot_phase = BootPhase::Game;
                            vm::text_trace!(
                                "[SCENE-CYCLE] start.mjo $main re-pushed at offset 0x{:X}",
                                main_off
                            );
                            eprintln!(
                                "[BOOT] main entry pushed at offset 0x{:X}", main_off
                            );
                        }
                        Err(e) if strict => return Err(e.to_string()),
                        Err(e) => eprintln!("[BOOT] failed to push main entry: {}", e),
                    }
                    next_flow = Flow::Poll;
                } else if phase == BootPhase::Game {
                    vm::text_trace!(
                        "[SCENE-CYCLE] Terminated in Game phase -> begin_outer_scene_cycle"
                    );
                    match begin_outer_scene_cycle(
                        self.vm.as_mut(),
                        self.host.as_mut(),
                        &self.profile,
                        start_idx,
                        main_off,
                    ) {
                        Ok((retired, scheduled)) => {
                            self.boot_phase = BootPhase::Game;
                            eprintln!(
                                "[BOOT] all contexts retired -> HOT_RESET scheduled {} callbacks; retired {} transient callbacks; main entry re-pushed at 0x{:X}",
                                scheduled, retired, main_off
                            );
                            next_flow = Flow::Poll;
                        }
                        Err(e) => {
                            if strict { return Err(e.to_string()); }
                            eprintln!("[BOOT] outer scene-cycle reset failed: {}", e);
                            next_flow = Flow::Wait;
                        }
                    }
                } else {
                    eprintln!("[VM] all contexts terminated (phase={:?})", phase);
                }
            }
            Err(e) => {
                if strict { return Err(e.to_string()); }
                eprintln!("[VM] error: {}", e);
                publish_frame = false;
            }
        }
        if post_load_refresh_due {
            self.host.save_refresh_after_restore();
            publish_frame = true;
        }
        let mut outcome = FrameOutcome {
            present_submitted: false,
            exit: false,
            flow: next_flow,
            cursor_warp: None,
            cursor_visible: None,
            fullscreen: None,
        };
        if publish_frame {
            let host_frame_started = engine::Instant::now();
            let frame = self.host.take_render_frame();
            runtime_cpu.host_frame_us = host_frame_started.elapsed().as_micros();
            self.loop_diag.host_frame_us = self
                .loop_diag
                .host_frame_us
                .wrapping_add(runtime_cpu.host_frame_us);
            if let Some(frame) = frame {
                if vm::frame_probe_enabled() {
                    let fullscreen = frame
                        .quads
                        .iter()
                        .enumerate()
                        .filter(|(_, quad)| quad.width >= 1000.0 && quad.height >= 560.0)
                        .map(|(index, quad)| {
                            format!(
                                "{index}:p{}:a{:.3}:xy({:.0},{:.0}):wh({:.0},{:.0}):src({:.0},{:.0},{:.0},{:.0}):m{}",
                                quad.page, quad.alpha, quad.x, quad.y, quad.width, quad
                                .height, quad.source_x, quad.source_y, quad.source_width,
                                quad.source_height, quad.draw_mode
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("|");
                    let dirty_pages = frame
                        .pages
                        .iter()
                        .map(|page| {
                            if page.width >= 1000 && page.height >= 560 {
                                let mut min_alpha = u8::MAX;
                                let mut max_alpha = u8::MIN;
                                let mut visible = 0usize;
                                let mut partial = 0usize;
                                let mut black = 0usize;
                                let mut dark_bands = [0usize; 4];
                                let mut rgb_hash = 0xcbf29ce484222325u64;
                                for (pixel_index, pixel) in page
                                    .pixels
                                    .chunks_exact(4)
                                    .enumerate()
                                {
                                    let alpha = pixel[3];
                                    min_alpha = min_alpha.min(alpha);
                                    max_alpha = max_alpha.max(alpha);
                                    visible += usize::from(alpha != 0);
                                    partial += usize::from(alpha != 0 && alpha != 255);
                                    black
                                        += usize::from(
                                            pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0,
                                        );
                                    let dark = u16::from(pixel[0]) + u16::from(pixel[1])
                                        + u16::from(pixel[2]) < 48;
                                    if dark {
                                        let row = pixel_index / page.width as usize;
                                        let band = (row * dark_bands.len() / page.height as usize)
                                            .min(dark_bands.len() - 1);
                                        dark_bands[band] += 1;
                                    }
                                    for channel in &pixel[..3] {
                                        rgb_hash ^= u64::from(*channel);
                                        rgb_hash = rgb_hash.wrapping_mul(0x100000001b3);
                                    }
                                }
                                format!(
                                    "{}@{}:a{}-{}:visible{}:partial{}:black{}:dark{:?}:rgb{:016x}",
                                    page.handle, page.revision, min_alpha, max_alpha, visible,
                                    partial, black, dark_bands, rgb_hash
                                )
                            } else {
                                format!("{}@{}", page.handle, page.revision)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    vm::text_trace!(
                        "[FRAME-PROBE] SUBMIT tick={} display={:?} epoch={} quads={} fullscreen=[{}] dirty_pages=[{}] released={:?}",
                        self.loop_diag.about_to_wait, frame.display_page, frame
                        .display_epoch, frame.quads.len(), fullscreen, dirty_pages, frame
                        .released_pages
                    );
                }
                self.loop_diag.submits = self.loop_diag.submits.wrapping_add(1);
                let submit_started = engine::Instant::now();
                submit(frame, runtime_cpu);
                if post_load_refresh_due {
                    self.post_load_refresh_pending = false;
                    eprintln!("[SAVE] post-restore display refresh submitted");
                }
                self.loop_diag.submit_us = self
                    .loop_diag
                    .submit_us
                    .wrapping_add(submit_started.elapsed().as_micros());
                outcome.present_submitted = true;
            }
        }
        if consume_scheduler_input_boundary
            && self.vm.consume_scheduler_input_boundary(self.host.as_mut())
        {
            outcome.flow = Flow::Poll;
        }
        outcome.cursor_warp = self.host.take_cursor_warp();
        outcome.cursor_visible = self.host.take_cursor_visibility();
        if let Some(fullscreen) = self.host.take_fullscreen_request() {
            outcome.fullscreen = Some(fullscreen);
            outcome.flow = Flow::Poll;
        }
        if self.host.has_active_animations() {
            outcome.flow = match outcome.flow {
                Flow::Poll => Flow::Poll,
                Flow::WaitUntilMicros(deadline_us) if deadline_us < 16_667 => {
                    Flow::WaitUntilMicros(deadline_us)
                }
                _ => Flow::WaitUntilMicros(16_667),
            };
        }
        if self.vm.native_fast_forward_active() {
            outcome.flow = Flow::Poll;
        }
        let settled_wait = scheduler_waiting
            && phase == BootPhase::Game
            && !post_load_refresh_due
            && outcome.flow != Flow::Poll
            && !self.host.has_active_animations()
            && !self.vm.native_fast_forward_active();
        if settled_wait {
            let now = engine::Instant::now();
            if self.system_persist.due(now) {
                self.system_persist.record(now);
                if !self.vm.persist_system_state(self.host.as_mut()) {
                    eprintln!(
                        "[SAVE] periodic system state persist failed; retrying after {}s",
                        SYSTEM_PERSIST_INTERVAL.as_secs()
                    );
                }
            }
        }
        self.loop_diag.report_if_due();
        Ok(outcome)
    }
    pub fn suspend_audio(&mut self) {
        self.host.suspend_audio();
    }
    pub fn resume_audio(&mut self) {
        self.host.resume_audio();
    }
    pub fn stop_audio(&mut self) {
        self.host.stop_audio();
    }
    pub fn persist_and_quit(&mut self) -> bool {
        self.vm.persist_system_state(self.host.as_mut())
    }
}
fn sync_title_extra_unlock(vm: &mut Vm, profile: &GameProfile) -> bool {
    let Some(flags) = profile.gameplay_flags else {
        return false;
    };
    let already_shown = vm
        .system_global_value(flags.title_extra_shown_flag)
        .and_then(vm::value::Value::as_int)
        .unwrap_or(0) != 0;
    let unlocked = flags
        .ending_unlock_flags
        .iter()
        .any(|key| {
            vm.system_global_value(*key).and_then(vm::value::Value::as_int).unwrap_or(0)
                != 0
        });
    if already_shown || !unlocked {
        return false;
    }
    vm.set_system_global_int(flags.title_extra_shown_flag, 1);
    true
}
fn invoke_hot_reset(
    vm: &mut Vm,
    profile: &GameProfile,
    first_render: i32,
    loaded: i32,
) -> Result<usize, vm::VmError> {
    let args = [
        vm::value::Value::int(first_render),
        vm::value::Value::string(Vec::new()),
        vm::value::Value::int(loaded),
    ];
    vm.invoke_host_func(profile.hot_reset_hash, &args, false)
}
fn begin_outer_scene_cycle(
    vm: &mut Vm,
    host: &mut EngineHost,
    profile: &GameProfile,
    start_idx: usize,
    main_off: usize,
) -> Result<(usize, usize), vm::VmError> {
    let preserve_audio = vm.take_scene_cycle_preserve_audio();
    if preserve_audio {
        host.reset_for_outer_scene_cycle_preserve_audio();
    } else {
        host.reset_for_outer_scene_cycle();
    }
    let retired_callbacks = vm.reset_for_outer_scene_cycle();
    if sync_title_extra_unlock(vm, profile) {
        eprintln!("[BOOT] synchronized persistent title Extra unlock state");
    }
    vm.start_scene(start_idx, main_off, "$main@GLOBAL")?;
    let scheduled_callbacks = invoke_hot_reset(vm, profile, 0, 0)?;
    Ok((retired_callbacks, scheduled_callbacks))
}
struct LoopDiagnostics {
    started: engine::Instant,
    about_to_wait: u64,
    redraws: u64,
    submits: u64,
    signals: [u64; 8],
    schedule_us: u128,
    host_frame_us: u128,
    submit_us: u128,
    draw_us: u128,
}
impl LoopDiagnostics {
    fn new() -> Self {
        Self {
            started: engine::Instant::now(),
            about_to_wait: 0,
            redraws: 0,
            submits: 0,
            signals: [0; 8],
            schedule_us: 0,
            host_frame_us: 0,
            submit_us: 0,
            draw_us: 0,
        }
    }
    fn report_if_due(&mut self) {
        let elapsed = self.started.elapsed();
        if elapsed < std::time::Duration::from_secs(1) {
            return;
        }
        if engine::diag::env_knob_bool("OSTB_LOOP_DIAG", false) {
            eprintln!(
                "[LOOP-PERF] ms={} about={} redraw={} submit={} waiting={} no_present={} budget={} root={} terminated={} load={} quit={} schedule_us={} host_us={} submit_us={} draw_us={}",
                elapsed.as_millis(), self.about_to_wait, self.redraws, self.submits, self
                .signals[0], self.signals[1], self.signals[2], self.signals[3], self
                .signals[4], self.signals[5], self.signals[6], self.schedule_us, self
                .host_frame_us, self.submit_us, self.draw_us,
            );
        }
        *self = Self::new();
    }
}
pub fn validate_window_size(
    width: u32,
    height: u32,
    internal_w: u32,
    internal_h: u32,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!("window dimensions must be non-zero, got {width}x{height}"));
    }
    if u64::from(width) * u64::from(internal_h)
        != u64::from(height) * u64::from(internal_w)
    {
        return Err(
            format!(
                "{width}x{height} is not proportional to the {internal_w}x{internal_h} logical resolution"
            ),
        );
    }
    Ok(())
}
pub fn window_to_logical(
    position: (f64, f64),
    size: (u32, u32),
    internal_w: u32,
    internal_h: u32,
) -> (i32, i32) {
    let (vx, vy, vw, vh) = engine::present_viewport(size, (internal_w, internal_h));
    let x = ((position.0 - vx) * f64::from(internal_w) / vw).floor() as i32;
    let y = ((position.1 - vy) * f64::from(internal_h) / vh).floor() as i32;
    (x.clamp(0, internal_w as i32 - 1), y.clamp(0, internal_h as i32 - 1))
}
pub fn logical_to_window(
    position: (i32, i32),
    size: (u32, u32),
    internal_w: u32,
    internal_h: u32,
) -> (f64, f64) {
    let (vx, vy, vw, vh) = engine::present_viewport(size, (internal_w, internal_h));
    (
        vx + f64::from(position.0) * vw / f64::from(internal_w),
        vy + f64::from(position.1) * vh / f64::from(internal_h),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_controls_map_to_vm_controls() {
        let legacy = engine::EngineControls::defaults_for_generation(103);
        let mapped = vm_controls_from_profile(&legacy);
        assert!(matches!(mapped.string_case, vm::controls::StringCase::Cp932));
        assert!(matches!(mapped.integer_parse, vm::controls::IntegerParse::Wrap32));
        assert_eq!(mapped.minmax_arguments, 2);
        assert!(mapped.empty_search_absent);
        assert!(!mapped.ultra_disable_returns_previous);
        assert_eq!(mapped.string_search_case_sensitive, legacy.string_search_case_sensitive);
        assert_eq!(mapped.ultra_fast_mode_available, legacy.ultra_fast_mode_available);

        let modern = engine::EngineControls::defaults_for_generation(104);
        let mapped = vm_controls_from_profile(&modern);
        assert!(matches!(mapped.string_case, vm::controls::StringCase::Cp932));
        assert!(matches!(mapped.integer_parse, vm::controls::IntegerParse::Wrap32));
        assert_eq!(mapped.minmax_arguments, 0);
        assert!(mapped.ultra_disable_returns_previous);

        let latest = engine::EngineControls::defaults_for_generation(105);
        let mapped = vm_controls_from_profile(&latest);
        assert!(matches!(mapped.string_case, vm::controls::StringCase::LatinFullwidth));
        assert!(matches!(mapped.integer_parse, vm::controls::IntegerParse::Saturate32));
        assert_eq!(mapped.minmax_arguments, 0);
        assert!(!mapped.empty_search_absent);
        assert!(mapped.ultra_disable_returns_previous);
    }
    #[test]
    fn persist_gate_waits_interval_and_backs_off_after_failed_attempt() {
        let base = engine::Instant::now();
        let mut gate = SystemPersistGate::default();
        assert!(gate.due(base));
        gate.record(base);
        assert!(!gate.due(base + SYSTEM_PERSIST_INTERVAL - std::time::Duration::from_millis(1)));
        assert!(gate.due(base + SYSTEM_PERSIST_INTERVAL));
        gate.record(base + SYSTEM_PERSIST_INTERVAL);
        assert!(!gate.due(base + SYSTEM_PERSIST_INTERVAL + std::time::Duration::from_secs(29)));
        assert!(gate.due(base + SYSTEM_PERSIST_INTERVAL * 2));
    }
    #[test]
    fn persist_gate_starts_armed_and_resets_on_load_boundary() {
        let gate = SystemPersistGate::armed_now();
        let now = engine::Instant::now();
        assert!(!gate.due(now));
        assert!(gate.due(now + SYSTEM_PERSIST_INTERVAL));
        let mut gate = SystemPersistGate::default();
        gate.record(now);
        assert!(!gate.due(now + std::time::Duration::from_secs(10)));
        gate.record(now + std::time::Duration::from_secs(10));
        assert!(!gate.due(now + SYSTEM_PERSIST_INTERVAL));
        assert!(gate.due(now + std::time::Duration::from_secs(10) + SYSTEM_PERSIST_INTERVAL));
    }
    #[test]
    fn present_viewport_and_pointer_mapping_preserve_aspect_ratio() {
        // 800x600 (4:3) on 1920x1080 (16:9): centered pillarbox (240, 0, 1440, 1080).
        let vp = engine::present_viewport((1920, 1080), (800, 600));
        assert_eq!(vp, (240.0, 0.0, 1440.0, 1080.0));
        assert_eq!(window_to_logical((240.0, 0.0), (1920, 1080), 800, 600), (0, 0));
        assert_eq!(window_to_logical((960.0, 540.0), (1920, 1080), 800, 600), (400, 300));
        // Left black bar clamps to 0, right black bar clamps to 799.
        assert_eq!(window_to_logical((100.0, 540.0), (1920, 1080), 800, 600), (0, 300));
        assert_eq!(window_to_logical((1800.0, 540.0), (1920, 1080), 800, 600), (799, 300));
        let (wx, wy) = logical_to_window((266, 517), (1920, 1080), 800, 600);
        assert_eq!(window_to_logical((wx + 0.5, wy + 0.5), (1920, 1080), 800, 600), (266, 517));

        // 1280x720 (16:9) on 2560x1600 (16:10 tablet): centered letterbox (0, 80, 2560, 1440).
        let vp_tablet = engine::present_viewport((2560, 1600), (1280, 720));
        assert_eq!(vp_tablet, (0.0, 80.0, 2560.0, 1440.0));
        assert_eq!(window_to_logical((1280.0, 800.0), (2560, 1600), 1280, 720), (640, 360));
        assert_eq!(window_to_logical((1280.0, 20.0), (2560, 1600), 1280, 720), (640, 0));
        assert_eq!(window_to_logical((1280.0, 1580.0), (2560, 1600), 1280, 720), (640, 719));

        // Matching 16:9 keeps full viewport with no bars.
        assert_eq!(
            engine::present_viewport((1920, 1080), (1024, 576)),
            (0.0, 0.0, 1920.0, 1080.0)
        );
    }
}

