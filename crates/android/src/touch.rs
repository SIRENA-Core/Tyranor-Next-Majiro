use std::time::{Duration, Instant};
use vm::host::{Input, PointerButton};
use winit::keyboard::{Key, NamedKey, NativeKeyCode, PhysicalKey};

pub const ANDROID_KEYCODE_BACK: u32 = 4;
pub const ANDROID_KEYCODE_MENU: u32 = 82;

const HOVER_WAIT_TIMEOUT: Duration = Duration::from_millis(120);
const SCRIPT_POLL_WAIT_TIMEOUT: Duration = Duration::from_millis(35);
/// 兜底超时按 60fps 估算。低帧率时热区的 `on_leave` / `on_enter` 各占一帧，只看挂钟会在悬停
/// 完成前就按下，被脚本当成点在空白处；因此还要求已处理的帧数达到同等水平。
const HOVER_WAIT_MIN_FRAMES: u32 = 8;
const SCRIPT_POLL_WAIT_MIN_FRAMES: u32 = 1;
const DRAG_FLUSH_THRESHOLD_PX: i32 = 8;

/// 判断 winit 键盘事件是否来自 Android 系统返回键或菜单键。
/// `winit`（`android-native-activity`）消费 `AInputQueue` 中的 `AKEYCODE_BACK(4)` /
/// `AKEYCODE_MENU(82)` 并返回 `InputStatus::Handled`，导致 Java 侧收不到按键；
/// 其发出的 `PhysicalKey::Unidentified(Android(4|82))` 又会被桌面键码表忽略。
pub fn is_android_back_or_menu(physical_key: PhysicalKey, logical_key: &Key) -> bool {
    matches!(
        physical_key,
        PhysicalKey::Unidentified(NativeKeyCode::Android(
            ANDROID_KEYCODE_BACK | ANDROID_KEYCODE_MENU
        ))
    ) || matches!(logical_key, Key::Named(NamedKey::BrowserBack))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TouchStage {
    /// 已发送 `PointerMove`，等待目标热区实际进入 hover 态（`state != 0`）、
    /// 或等待脚本至少完整轮询一次新指针位置后再送左键按下（均带超时兜底）。
    HoverWait {
        id: u64,
        origin: (i32, i32),
        pos: (i32, i32),
        started_at: Instant,
        poll_gen_at_start: u64,
        needs_move_poll: bool,
        released: bool,
    },
    /// 已发送左键按下，手指尚未抬起（拖动滑块或常规按住）。
    Pressed { id: u64, pos: (i32, i32) },
    /// 快速轻点：左键按下已送入当前帧，下一帧再补发抬起，避免脚本未观测到按下状态。
    PendingRelease { pos: (i32, i32) },
}

/// Android 触屏输入序列化器：
/// - 命中未 hover 引擎热区时，等待热区完成 `on_leave` / `on_enter`（带超时兜底）后再送左键按下；
/// - 触点换到新位置时，先让脚本完整轮询一次指针移动（通过 `pointer_poll_generation` 推进判定，
///   不轮询时由较短上限兜底）再发左键按下，解决脚本自轮询按钮（如底栏）首次单击只悬停不触发；
/// - 同坐标复点零延迟直出，快速轻点不丢点击也不重发，滑块拖动超过阈值立刻按下连续跟随。
#[derive(Debug, Default)]
pub struct TouchTapSequencer {
    stage: Option<TouchStage>,
    last_dispatched_pos: Option<(i32, i32)>,
    /// 当前触点已等待的帧数。
    waited_frames: u32,
}

impl TouchTapSequencer {
    pub fn new() -> Self {
        Self {
            stage: None,
            last_dispatched_pos: None,
            waited_frames: 0,
        }
    }

    /// 下一帧需要立即轮询（如刚发出按下等待补发抬起，或 hover/轮询已就绪待发按下）。
    pub fn needs_immediate_poll(&self, hover_pending: bool, poll_gen: u64) -> bool {
        match self.stage {
            Some(TouchStage::PendingRelease { .. }) => true,
            Some(TouchStage::HoverWait {
                poll_gen_at_start,
                needs_move_poll,
                ..
            }) => !hover_pending && (!needs_move_poll || poll_gen != poll_gen_at_start),
            _ => false,
        }
    }

    /// 仍在等待热区 hover 或脚本指针轮询时返回超时兜底截止时间，用于限制 `ControlFlow::Wait` 睡眠上限。
    pub fn hover_wait_deadline(&self, hover_pending: bool) -> Option<Instant> {
        match self.stage {
            Some(TouchStage::HoverWait {
                started_at,
                needs_move_poll,
                ..
            }) => {
                if hover_pending {
                    Some(started_at + HOVER_WAIT_TIMEOUT)
                } else if needs_move_poll {
                    Some(started_at + SCRIPT_POLL_WAIT_TIMEOUT)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// 返回当前正在等待 hover 的目标逻辑坐标。
    pub fn pending_hover_pos(&self) -> Option<(i32, i32)> {
        match self.stage {
            Some(TouchStage::HoverWait { pos, .. }) => Some(pos),
            _ => None,
        }
    }

    pub fn on_start(
        &mut self,
        id: u64,
        pos: (i32, i32),
        now: Instant,
        poll_gen: u64,
    ) -> Vec<Input> {
        let mut out = Vec::new();
        match self.stage {
            // 仍在按住另一根手指时忽略多指副触点。
            Some(TouchStage::HoverWait { released: false, .. } | TouchStage::Pressed { .. }) => {
                return out;
            }
            // 上一次快速轻点仍在收尾：先刷完上一次点击，再开始新触点，避免误触旧位置。
            Some(TouchStage::HoverWait {
                pos: prev_pos,
                released: true,
                ..
            }) => {
                out.push(left_button(true, prev_pos));
                out.push(left_button(false, prev_pos));
            }
            Some(TouchStage::PendingRelease { pos: prev_pos }) => {
                out.push(left_button(false, prev_pos));
            }
            None => {}
        }
        let needs_move_poll = self.last_dispatched_pos != Some(pos);
        self.last_dispatched_pos = Some(pos);
        self.waited_frames = 0;
        self.stage = Some(TouchStage::HoverWait {
            id,
            origin: pos,
            pos,
            started_at: now,
            poll_gen_at_start: poll_gen,
            needs_move_poll,
            released: false,
        });
        out.push(Input::PointerMove { x: pos.0, y: pos.1 });
        out
    }

    pub fn on_move(&mut self, id: u64, pos: (i32, i32)) -> Vec<Input> {
        let mut out = Vec::new();
        match self.stage {
            Some(TouchStage::HoverWait {
                id: active_id,
                origin,
                started_at,
                poll_gen_at_start,
                needs_move_poll,
                released: false,
                ..
            }) if active_id == id => {
                let delta = (pos.0 - origin.0).abs().max((pos.1 - origin.1).abs());
                self.last_dispatched_pos = Some(pos);
                if delta > DRAG_FLUSH_THRESHOLD_PX {
                    // 明显拖动（如配置滑块）：立即在起点补发按下再移动，保证拖拽手感连贯。
                    out.push(left_button(true, origin));
                    out.push(Input::PointerMove { x: pos.0, y: pos.1 });
                    self.stage = Some(TouchStage::Pressed { id, pos });
                } else {
                    self.stage = Some(TouchStage::HoverWait {
                        id,
                        origin,
                        pos,
                        started_at,
                        poll_gen_at_start,
                        needs_move_poll,
                        released: false,
                    });
                    out.push(Input::PointerMove { x: pos.0, y: pos.1 });
                }
            }
            Some(TouchStage::Pressed { id: active_id, .. }) if active_id == id => {
                self.last_dispatched_pos = Some(pos);
                self.stage = Some(TouchStage::Pressed { id, pos });
                out.push(Input::PointerMove { x: pos.0, y: pos.1 });
            }
            _ => {}
        }
        out
    }

    pub fn on_end(&mut self, id: u64, pos: (i32, i32)) -> Vec<Input> {
        match self.stage {
            Some(TouchStage::HoverWait {
                id: active_id,
                origin,
                started_at,
                poll_gen_at_start,
                needs_move_poll,
                ..
            }) if active_id == id => {
                self.stage = Some(TouchStage::HoverWait {
                    id,
                    origin,
                    pos,
                    started_at,
                    poll_gen_at_start,
                    needs_move_poll,
                    released: true,
                });
                Vec::new()
            }
            Some(TouchStage::Pressed { id: active_id, .. }) if active_id == id => {
                self.last_dispatched_pos = Some(pos);
                self.stage = None;
                vec![left_button(false, pos)]
            }
            _ => Vec::new(),
        }
    }

    /// 每帧 `session.on_frame()` 之前调用：
    /// - 命中引擎热区时，等待 `hover_pending == false`，或同时达到 `HOVER_WAIT_TIMEOUT` 与
    ///   `HOVER_WAIT_MIN_FRAMES`；
    /// - 触点换到新位置时，等待脚本至少轮询一次指针（`poll_gen != poll_gen_at_start`）
    ///   或同时达到 `SCRIPT_POLL_WAIT_TIMEOUT` 与 `SCRIPT_POLL_WAIT_MIN_FRAMES`；
    /// - 就绪后产出左键按下；若为快速轻点则在下一帧产出左键抬起。
    pub fn before_frame(
        &mut self,
        hover_pending: bool,
        poll_gen: u64,
        now: Instant,
    ) -> Vec<Input> {
        match self.stage {
            Some(TouchStage::HoverWait {
                id,
                pos,
                started_at,
                poll_gen_at_start,
                needs_move_poll,
                released,
                ..
            }) => {
                let elapsed = now.saturating_duration_since(started_at);
                let keep_waiting = if hover_pending {
                    elapsed < HOVER_WAIT_TIMEOUT || self.waited_frames < HOVER_WAIT_MIN_FRAMES
                } else {
                    needs_move_poll
                        && poll_gen == poll_gen_at_start
                        && (elapsed < SCRIPT_POLL_WAIT_TIMEOUT
                            || self.waited_frames < SCRIPT_POLL_WAIT_MIN_FRAMES)
                };
                if keep_waiting {
                    self.waited_frames = self.waited_frames.saturating_add(1);
                    return Vec::new();
                }
                self.last_dispatched_pos = Some(pos);
                if released {
                    self.stage = Some(TouchStage::PendingRelease { pos });
                    vec![left_button(true, pos)]
                } else {
                    self.stage = Some(TouchStage::Pressed { id, pos });
                    vec![left_button(true, pos)]
                }
            }
            Some(TouchStage::PendingRelease { pos }) => {
                self.last_dispatched_pos = Some(pos);
                self.stage = None;
                vec![left_button(false, pos)]
            }
            _ => Vec::new(),
        }
    }

    /// 失焦或退后台时取消当前触点；若已按下则补发抬起，防止卡键。
    pub fn cancel_all(&mut self) -> Vec<Input> {
        match self.stage.take() {
            Some(TouchStage::Pressed { pos, .. } | TouchStage::PendingRelease { pos }) => {
                vec![left_button(false, pos)]
            }
            _ => Vec::new(),
        }
    }
}

fn left_button(pressed: bool, pos: (i32, i32)) -> Input {
    Input::PointerButton {
        button: PointerButton::Left,
        pressed,
        x: pos.0,
        y: pos.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::{EngineHost, Vfs};
    use vm::host::{FrameInputCallbacks, Host as _, Hotspot};
    use winit::keyboard::KeyCode;

    #[test]
    fn android_back_and_menu_detection_matches_only_expected_keys() {
        assert!(is_android_back_or_menu(
            PhysicalKey::Unidentified(NativeKeyCode::Android(ANDROID_KEYCODE_BACK)),
            &Key::Named(NamedKey::BrowserBack),
        ));
        assert!(is_android_back_or_menu(
            PhysicalKey::Unidentified(NativeKeyCode::Android(ANDROID_KEYCODE_MENU)),
            &Key::Unidentified(winit::keyboard::NativeKey::Android(ANDROID_KEYCODE_MENU)),
        ));
        assert!(is_android_back_or_menu(
            PhysicalKey::Code(KeyCode::BrowserBack),
            &Key::Named(NamedKey::BrowserBack),
        ));
        assert!(!is_android_back_or_menu(
            PhysicalKey::Code(KeyCode::Escape),
            &Key::Named(NamedKey::Escape),
        ));
        assert!(!is_android_back_or_menu(
            PhysicalKey::Code(KeyCode::Enter),
            &Key::Named(NamedKey::Enter),
        ));
    }

    #[test]
    fn single_fast_tap_waits_for_actual_hotspot_hover_even_with_idle_ticks() {
        let vfs = Vfs::from_memory(Vec::new()).expect("memory vfs");
        let mut host = EngineHost::new(vfs);
        let ctx = 0;
        let depth = 8;
        host.set_frame_input_callbacks(
            ctx,
            depth,
            FrameInputCallbacks {
                event_a: 0x63C5_421A,
                event_b: 0,
                event_c: 0,
                key_event: 0,
            },
        );
        host.add_hotspot(
            ctx,
            depth,
            Hotspot {
                id: 1,
                x: 0,
                y: 40,
                width: 800,
                height: 70,
                on_enter: 0x6539_B191,
                on_leave: 0x3433_B0FC,
                on_click: 0xF8AB_C279,
                group: -1,
            },
        );
        host.add_hotspot(
            ctx,
            depth,
            Hotspot {
                id: 2,
                x: 0,
                y: 110,
                width: 800,
                height: 70,
                on_enter: 0x6539_B191,
                on_leave: 0x3433_B0FC,
                on_click: 0xF8AB_C279,
                group: -1,
            },
        );

        let t0 = Instant::now();
        let mut seq = TouchTapSequencer::new();
        for input in seq.on_start(1, (400, 75), t0, host.pointer_poll_generation()) {
            host.deliver_input(input);
        }
        for input in seq.on_end(1, (400, 75)) {
            host.deliver_input(input);
        }

        // 模拟脚本处于 16ms 定时睡眠：前 5 次轮询 VM 尚未执行 hotspot_process，不应提前发按下。
        for ms in 1..=5 {
            let pending = seq
                .pending_hover_pos()
                .is_some_and(|(x, y)| host.hotspot_hover_pending_at(x, y));
            assert!(pending);
            assert!(
                seq.before_frame(
                    pending,
                    host.pointer_poll_generation(),
                    t0 + Duration::from_millis(ms),
                )
                .is_empty()
            );
        }

        // 第 16ms 脚本醒来执行 hotspot_process -> 完成 on_enter 后再发左键按下 -> 触发 on_click。
        let mut fired = Vec::new();
        for step in 0..4 {
            let now = t0 + Duration::from_millis(16 + step * 16);
            let pending = seq
                .pending_hover_pos()
                .is_some_and(|(x, y)| host.hotspot_hover_pending_at(x, y));
            for input in seq.before_frame(pending, host.pointer_poll_generation(), now) {
                host.deliver_input(input);
            }
            host.begin_scheduler_tick();
            if let Some(ev) = host.hotspot_process(ctx, depth) {
                fired.push((ev.callback_hash, *ev.args.last().unwrap_or(&-1)));
            }
        }
        assert_eq!(
            fired,
            vec![(0x6539_B191, 1), (0xF8AB_C279, 1)],
            "first tap must wait for real on_enter then click button 1 without event_a"
        );
        assert!(!seq.needs_immediate_poll(false, host.pointer_poll_generation()));
        assert!(seq.hover_wait_deadline(false).is_none());

        // 切换到按钮 2 单击：依次触发按钮 1 on_leave、按钮 2 on_enter、按钮 2 on_click。
        let t1 = t0 + Duration::from_millis(200);
        for input in seq.on_start(2, (400, 145), t1, host.pointer_poll_generation()) {
            host.deliver_input(input);
        }
        for input in seq.on_end(2, (400, 145)) {
            host.deliver_input(input);
        }
        fired.clear();
        for step in 0..5 {
            let now = t1 + Duration::from_millis(step * 16);
            let pending = seq
                .pending_hover_pos()
                .is_some_and(|(x, y)| host.hotspot_hover_pending_at(x, y));
            for input in seq.before_frame(pending, host.pointer_poll_generation(), now) {
                host.deliver_input(input);
            }
            host.begin_scheduler_tick();
            if let Some(ev) = host.hotspot_process(ctx, depth) {
                fired.push((ev.callback_hash, *ev.args.last().unwrap_or(&-1)));
            }
        }
        assert_eq!(
            fired,
            vec![(0x3433_B0FC, 1), (0x6539_B191, 2), (0xF8AB_C279, 2)],
            "switching to button 2 must leave 1, enter 2, and click 2 in one tap"
        );
    }

    #[test]
    fn low_frame_rate_tap_still_leaves_enters_and_clicks_in_order() {
        let mut host = EngineHost::new(Vfs::from_memory(Vec::new()).expect("memory vfs"));
        let (ctx, depth) = (0, 3);
        host.set_frame_input_callbacks(
            ctx,
            depth,
            FrameInputCallbacks { event_a: 0xA, event_b: 0, event_c: 0, key_event: 0 },
        );
        for id in 1..=2 {
            host.add_hotspot(
                ctx,
                depth,
                Hotspot {
                    id,
                    x: 0,
                    y: id * 100,
                    width: 100,
                    height: 50,
                    on_enter: 0xE,
                    on_leave: 0x1,
                    on_click: 0xC,
                    group: -1,
                },
            );
        }
        let mut seq = TouchTapSequencer::new();
        let mut now = Instant::now();
        let mut fired = Vec::new();
        for (touch, y) in [(1, 110), (2, 210)] {
            for input in seq.on_start(touch, (10, y), now, host.pointer_poll_generation()) {
                host.deliver_input(input);
            }
            assert!(seq.on_end(touch, (10, y)).is_empty());
            // 每帧 130ms，且脚本隔帧才检查一次热区：挂钟早已超过兜底时间。
            for frame in 0..10 {
                let pending = seq
                    .pending_hover_pos()
                    .is_some_and(|(x, y)| host.hotspot_hover_pending_at(x, y));
                for input in seq.before_frame(pending, host.pointer_poll_generation(), now) {
                    host.deliver_input(input);
                }
                host.begin_scheduler_tick();
                if frame % 2 == 1 {
                    if let Some(event) = host.hotspot_process(ctx, depth) {
                        fired.push((event.callback_hash, *event.args.last().unwrap()));
                    }
                }
                now += Duration::from_millis(130);
            }
        }
        assert_eq!(fired, vec![(0xE, 1), (0xC, 1), (0x1, 1), (0xE, 2), (0xC, 2)]);
    }

    fn summarize(inputs: Vec<Input>) -> Vec<(&'static str, i32, i32)> {
        inputs
            .into_iter()
            .map(|input| match input {
                Input::PointerMove { x, y } => ("move", x, y),
                Input::PointerButton {
                    button: PointerButton::Left,
                    pressed: true,
                    x,
                    y,
                } => ("left_down", x, y),
                Input::PointerButton {
                    button: PointerButton::Left,
                    pressed: false,
                    x,
                    y,
                } => ("left_up", x, y),
                _ => ("other", 0, 0),
            })
            .collect()
    }

    #[test]
    fn non_hotspot_tap_and_drag_emit_without_delay_and_timeout_guards_stuck_hover() {
        let t0 = Instant::now();
        let mut seq = TouchTapSequencer::new();
        assert_eq!(
            summarize(seq.on_start(1, (100, 200), t0, 10)),
            vec![("move", 100, 200)]
        );
        // 新坐标首帧先让脚本观察到 PointerMove（poll_gen 未变化时不立即发按下）。
        assert!(seq.before_frame(false, 10, t0).is_empty());
        // 脚本轮询一次坐标（poll_gen 推进到 11）后，立即发左键按下。
        assert!(seq.needs_immediate_poll(false, 11));
        assert_eq!(
            summarize(seq.before_frame(false, 11, t0 + Duration::from_millis(16))),
            vec![("left_down", 100, 200)]
        );
        assert_eq!(
            summarize(seq.on_move(1, (160, 200))),
            vec![("move", 160, 200)]
        );
        assert_eq!(
            summarize(seq.on_end(1, (160, 200))),
            vec![("left_up", 160, 200)]
        );

        // 同坐标再次轻点（如连续推进正文）：无需再等移动轮询，当帧零延迟发按下。
        assert_eq!(
            summarize(seq.on_start(2, (160, 200), t0 + Duration::from_millis(50), 11)),
            vec![("move", 160, 200)]
        );
        assert_eq!(
            summarize(seq.before_frame(false, 11, t0 + Duration::from_millis(50))),
            vec![("left_down", 160, 200)]
        );
        assert_eq!(
            summarize(seq.on_end(2, (160, 200))),
            vec![("left_up", 160, 200)]
        );

        // 拖动超过阈值即使 hover_pending=true 也会立刻发按下并跟随移动（滑块拖动）。
        let _ = seq.on_start(3, (100, 200), t0, 11);
        assert_eq!(
            summarize(seq.on_move(3, (120, 200))),
            vec![("left_down", 100, 200), ("move", 120, 200)]
        );
        assert_eq!(summarize(seq.cancel_all()), vec![("left_up", 120, 200)]);

        // 兜底超时：引擎热区 hover 一直未就绪时，满 HOVER_WAIT_TIMEOUT 且帧数足够才放行按下。
        let _ = seq.on_start(4, (50, 60), t0, 11);
        for _ in 0..HOVER_WAIT_MIN_FRAMES {
            assert!(seq.before_frame(true, 11, t0 + Duration::from_millis(50)).is_empty());
        }
        assert_eq!(
            summarize(seq.before_frame(true, 11, t0 + HOVER_WAIT_TIMEOUT)),
            vec![("left_down", 50, 60)]
        );
        assert_eq!(summarize(seq.cancel_all()), vec![("left_up", 50, 60)]);
        assert!(seq.cancel_all().is_empty());
    }

    #[test]
    fn script_polled_button_fast_tap_waits_one_poll_and_never_drops_or_doubles() {
        let vfs = Vfs::from_memory(Vec::new()).expect("memory vfs");
        let mut host = EngineHost::new(vfs);
        let t0 = Instant::now();
        let mut seq = TouchTapSequencer::new();

        // 快速轻点未注册引擎热区的脚本自轮询按钮（如底栏 LOG），抬起早于按下发出。
        assert_eq!(
            summarize(seq.on_start(1, (850, 560), t0, host.pointer_poll_generation())),
            vec![("move", 850, 560)]
        );
        assert!(seq.on_end(1, (850, 560)).is_empty());

        // 帧 1：脚本尚未轮询新坐标，只收到 PointerMove，不发按下。
        assert!(
            seq.before_frame(false, host.pointer_poll_generation(), t0)
                .is_empty()
        );
        // 模拟脚本在该帧读取 $mouse_x/$mouse_y 更新按钮悬停态。
        assert_eq!(host.mouse_x(), 0); // host 未 deliver_input，仅验证轮询计数推进
        let _ = host.mouse_y();
        assert!(seq.needs_immediate_poll(false, host.pointer_poll_generation()));

        // 帧 2：脚本已完成一次指针轮询，发出左键按下并进入 PendingRelease。
        assert_eq!(
            summarize(seq.before_frame(
                false,
                host.pointer_poll_generation(),
                t0 + Duration::from_millis(16),
            )),
            vec![("left_down", 850, 560)]
        );
        assert!(seq.needs_immediate_poll(false, host.pointer_poll_generation()));

        // 帧 3：补发左键抬起，此后不再产生多余事件。
        assert_eq!(
            summarize(seq.before_frame(
                false,
                host.pointer_poll_generation(),
                t0 + Duration::from_millis(32),
            )),
            vec![("left_up", 850, 560)]
        );
        assert!(
            seq.before_frame(
                false,
                host.pointer_poll_generation(),
                t0 + Duration::from_millis(48),
            )
            .is_empty()
        );
    }

    #[test]
    fn non_polling_script_uses_short_timeout_and_rapid_taps_do_not_misclick() {
        let t0 = Instant::now();
        let mut seq = TouchTapSequencer::new();

        // 1. 脚本不轮询指针时，超过 SCRIPT_POLL_WAIT_TIMEOUT（35ms）仍必须发出按下。
        let _ = seq.on_start(1, (300, 400), t0, 0);
        let _ = seq.on_end(1, (300, 400));
        assert!(seq.before_frame(false, 0, t0 + Duration::from_millis(20)).is_empty());
        assert_eq!(
            summarize(seq.before_frame(false, 0, t0 + SCRIPT_POLL_WAIT_TIMEOUT)),
            vec![("left_down", 300, 400)]
        );
        assert_eq!(
            summarize(seq.before_frame(false, 0, t0 + SCRIPT_POLL_WAIT_TIMEOUT + Duration::from_millis(16))),
            vec![("left_up", 300, 400)]
        );

        // 2. 快速连续点按钮 A 再点按钮 B：A 未发完时点 B，先在 A 完成按下/抬起再移到 B，不误触。
        let t1 = t0 + Duration::from_millis(100);
        assert_eq!(
            summarize(seq.on_start(2, (100, 560), t1, 5)),
            vec![("move", 100, 560)]
        );
        assert!(seq.on_end(2, (100, 560)).is_empty());
        assert_eq!(
            summarize(seq.on_start(3, (220, 560), t1 + Duration::from_millis(5), 5)),
            vec![
                ("left_down", 100, 560),
                ("left_up", 100, 560),
                ("move", 220, 560),
            ]
        );
        // 多指副触点在主指按住期间被忽略。
        assert!(seq.on_start(4, (500, 500), t1 + Duration::from_millis(8), 5).is_empty());
    }
}
