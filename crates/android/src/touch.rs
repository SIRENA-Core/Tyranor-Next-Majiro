use std::time::{Duration, Instant};
use vm::host::{Input, PointerButton};
use winit::keyboard::{Key, NamedKey, NativeKeyCode, PhysicalKey};

pub const ANDROID_KEYCODE_BACK: u32 = 4;
pub const ANDROID_KEYCODE_MENU: u32 = 82;

const HOVER_WAIT_TIMEOUT: Duration = Duration::from_millis(120);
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
    /// 已发送 `PointerMove`，等待目标热区实际进入 hover 态（`state != 0`）或超时后再送左键按下。
    HoverWait {
        id: u64,
        origin: (i32, i32),
        pos: (i32, i32),
        started_at: Instant,
        released: bool,
    },
    /// 已发送左键按下，手指尚未抬起（拖动滑块或常规按住）。
    Pressed { id: u64, pos: (i32, i32) },
    /// 快速轻点：左键按下已送入当前帧，下一帧再补发抬起，避免脚本未观测到按下状态。
    PendingRelease { pos: (i32, i32) },
}

/// Android 触屏输入序列化器：命中未 hover 热区时等待脚本完成 `on_leave` / `on_enter`
/// 后再送出左键按下；非热区或已 hover 时零延迟直出，同时保证快速轻点不丢点击、滑块拖动连续响应。
#[derive(Debug, Default)]
pub struct TouchTapSequencer {
    stage: Option<TouchStage>,
}

impl TouchTapSequencer {
    pub fn new() -> Self {
        Self { stage: None }
    }

    /// 下一帧需要立即轮询（如刚发出按下等待补发抬起，或 hover 已就绪待发按下）。
    pub fn needs_immediate_poll(&self) -> bool {
        matches!(self.stage, Some(TouchStage::PendingRelease { .. }))
    }

    /// 仍在等待热区 hover 时返回超时兜底截止时间，用于限制 `ControlFlow::Wait` 睡眠上限。
    pub fn hover_wait_deadline(&self) -> Option<Instant> {
        match self.stage {
            Some(TouchStage::HoverWait { started_at, .. }) => Some(started_at + HOVER_WAIT_TIMEOUT),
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

    pub fn on_start(&mut self, id: u64, pos: (i32, i32), now: Instant) -> Vec<Input> {
        let mut out = Vec::new();
        match self.stage {
            // 仍在按住另一根手指时忽略多指副触点。
            Some(TouchStage::HoverWait { released: false, .. } | TouchStage::Pressed { .. }) => {
                return out;
            }
            // 上一次快速轻点仍在收尾：先刷完上一次点击，再开始新触点。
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
        self.stage = Some(TouchStage::HoverWait {
            id,
            origin: pos,
            pos,
            started_at: now,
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
                released: false,
                ..
            }) if active_id == id => {
                let delta = (pos.0 - origin.0).abs().max((pos.1 - origin.1).abs());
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
                        released: false,
                    });
                    out.push(Input::PointerMove { x: pos.0, y: pos.1 });
                }
            }
            Some(TouchStage::Pressed { id: active_id, .. }) if active_id == id => {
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
                ..
            }) if active_id == id => {
                self.stage = Some(TouchStage::HoverWait {
                    id,
                    origin,
                    pos,
                    started_at,
                    released: true,
                });
                Vec::new()
            }
            Some(TouchStage::Pressed { id: active_id, .. }) if active_id == id => {
                self.stage = None;
                vec![left_button(false, pos)]
            }
            _ => Vec::new(),
        }
    }

    /// 每帧 `session.on_frame()` 之前调用：当目标热区已进入 hover 态（`hover_pending == false`）
    /// 或等待超时时产出左键按下；若为快速轻点则在下一帧产出左键抬起。
    pub fn before_frame(&mut self, hover_pending: bool, now: Instant) -> Vec<Input> {
        match self.stage {
            Some(TouchStage::HoverWait {
                id,
                pos,
                started_at,
                released,
                ..
            }) => {
                let timed_out = now.saturating_duration_since(started_at) >= HOVER_WAIT_TIMEOUT;
                if hover_pending && !timed_out {
                    return Vec::new();
                }
                if released {
                    self.stage = Some(TouchStage::PendingRelease { pos });
                    vec![left_button(true, pos)]
                } else {
                    self.stage = Some(TouchStage::Pressed { id, pos });
                    vec![left_button(true, pos)]
                }
            }
            Some(TouchStage::PendingRelease { pos }) => {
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
        for input in seq.on_start(1, (400, 75), t0) {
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
            assert!(seq.before_frame(pending, t0 + Duration::from_millis(ms)).is_empty());
        }

        // 第 16ms 脚本醒来执行 hotspot_process -> 完成 on_enter 后再发左键按下 -> 触发 on_click。
        let mut fired = Vec::new();
        for step in 0..4 {
            let now = t0 + Duration::from_millis(16 + step * 16);
            let pending = seq
                .pending_hover_pos()
                .is_some_and(|(x, y)| host.hotspot_hover_pending_at(x, y));
            for input in seq.before_frame(pending, now) {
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
        assert!(!seq.needs_immediate_poll());
        assert!(seq.hover_wait_deadline().is_none());

        // 切换到按钮 2 单击：依次触发按钮 1 on_leave、按钮 2 on_enter、按钮 2 on_click。
        let t1 = t0 + Duration::from_millis(200);
        for input in seq.on_start(2, (400, 145), t1) {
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
            for input in seq.before_frame(pending, now) {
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
            summarize(seq.on_start(1, (100, 200), t0)),
            vec![("move", 100, 200)]
        );
        // 非热区：hover_pending=false，当帧立即发按下。
        assert_eq!(
            summarize(seq.before_frame(false, t0)),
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

        // 拖动超过阈值即使 hover_pending=true 也会立刻发按下并跟随移动。
        let _ = seq.on_start(2, (100, 200), t0);
        assert_eq!(
            summarize(seq.on_move(2, (120, 200))),
            vec![("left_down", 100, 200), ("move", 120, 200)]
        );
        assert_eq!(summarize(seq.cancel_all()), vec![("left_up", 120, 200)]);

        // 兜底超时：即使 hover_pending 一直为 true，超过 HOVER_WAIT_TIMEOUT 也会放行按下。
        let _ = seq.on_start(3, (50, 60), t0);
        assert!(seq.before_frame(true, t0 + Duration::from_millis(50)).is_empty());
        assert_eq!(
            summarize(seq.before_frame(true, t0 + HOVER_WAIT_TIMEOUT)),
            vec![("left_down", 50, 60)]
        );
        assert_eq!(summarize(seq.cancel_all()), vec![("left_up", 50, 60)]);
        assert!(seq.cancel_all().is_empty());
    }
}
