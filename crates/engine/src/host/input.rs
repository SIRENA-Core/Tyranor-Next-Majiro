use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
static KEYBOARD_DISABLED: AtomicBool = AtomicBool::new(false);
#[derive(Clone)]
struct CaptureButtonState {
    down: bool,
    prev_down: bool,
    drag: bool,
    prev_drag: bool,
    press_x: i32,
    press_y: i32,
    prev_press_x: i32,
    prev_press_y: i32,
    pending_click_ms: Option<i32>,
    pending_click_x: i32,
    pending_click_y: i32,
    double: bool,
    double_held: bool,
    drag_ended: bool,
    release_pending: bool,
}
impl Default for CaptureButtonState {
    fn default() -> Self {
        Self {
            down: false,
            prev_down: false,
            drag: false,
            prev_drag: false,
            press_x: 0,
            press_y: 0,
            prev_press_x: 0,
            prev_press_y: 0,
            pending_click_ms: None,
            pending_click_x: 0,
            pending_click_y: 0,
            double: false,
            double_held: false,
            drag_ended: false,
            release_pending: false,
        }
    }
}
struct CaptureState {
    depth: i32,
    callbacks: [u32; 3],
    left_callbacks: [u32; 7],
    right_callbacks: [u32; 7],
    left: CaptureButtonState,
    right: CaptureButtonState,
    x: i32,
    y: i32,
    last_x: i32,
    last_y: i32,
    cancelled: bool,
}
impl Default for CaptureState {
    fn default() -> Self {
        Self {
            depth: 0,
            callbacks: [0; 3],
            left_callbacks: [0; 7],
            right_callbacks: [0; 7],
            left: CaptureButtonState::default(),
            right: CaptureButtonState::default(),
            x: 0,
            y: 0,
            last_x: 0,
            last_y: 0,
            cancelled: false,
        }
    }
}
fn capture_state() -> &'static std::sync::Mutex<CaptureState> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<CaptureState>> =
        std::sync::OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(CaptureState::default()))
}
const INDEX_LEFT: usize = 130;
const INDEX_RIGHT: usize = 131;
const INDEX_UP: usize = 132;
const INDEX_DOWN: usize = 133;
const INDEX_MIDDLE: usize = 136;
const INDEX_AUX: usize = 147;
const INDEX_PGUP: usize = 33;
const INDEX_PGDN: usize = 34;
const CLICK_DEBOUNCE_MS: i32 = 350;
impl EngineHost {
    pub(super) fn reset_input_for_load_impl(&mut self) {
        self.key_live_held.fill(false);
        self.key_live_pressed_ms.fill(0);
        self.key_snapshot_held.fill(false);
        self.key_snapshot_pressed_ms.fill(0);
        self.input_snapshot_generation = self.input_snapshot_generation.wrapping_add(1);
        self.snapshot_button_edges = [false; 3];
        self.input_contexts.clear();
        self.viewport_offset = (0, 0);
        self.click_suppression_mask = 0;
        self.click_suppression_remaining = 0;
        self.click_suppression_last_ms = NO_LAST_CLICK_MS;
        if let Some(page) = self.movie_texture_page.take() {
            self.release_unowned_page(base_page_handle(page));
            self.movie_texture_frame_revision = None;
        }
        KEYBOARD_DISABLED.store(false, Ordering::Relaxed);
        if let Ok(mut state) = capture_state().lock() {
            *state = CaptureState::default();
        }
    }
    pub(super) fn kb_read_impl(&mut self, key: i32) -> bool {
        if !(0..256).contains(&key) {
            return false;
        }
        let index = key as usize;
        let pressed = self.key_live_pressed_ms[index] != 0
            || self.key_snapshot_pressed_ms[index] != 0;
        if pressed {
            self.key_live_pressed_ms[index] = 0;
            self.key_snapshot_pressed_ms[index] = 0;
        }
        pressed
    }
    pub(super) fn set_keyboard_disabled_impl(&mut self, disabled: bool) -> bool {
        let previous = KEYBOARD_DISABLED.swap(disabled, Ordering::Relaxed);
        if !disabled {
            self.key_live_pressed_ms.fill(0);
            self.key_snapshot_pressed_ms.fill(0);
            for index in 0..self.key_live_held.len() {
                if !matches!(index, INDEX_LEFT | INDEX_RIGHT | INDEX_MIDDLE) {
                    self.key_live_held[index] = false;
                    self.key_snapshot_held[index] = false;
                }
            }
        }
        previous
    }
    pub(super) fn mouse_capture_init_impl(&mut self, callbacks: [u32; 3]) {
        let x = self.mouse_x_impl();
        let y = self.mouse_y_impl();
        if let Ok(mut state) = capture_state().lock() {
            state.callbacks = callbacks;
            state.depth += 1;
            state.x = x;
            state.y = y;
            state.last_x = x;
            state.last_y = y;
            state.left = CaptureButtonState::default();
            state.right = CaptureButtonState::default();
            state.cancelled = false;
        }
    }
    pub(super) fn mouse_capture_end_impl(&mut self) {
        if let Ok(mut state) = capture_state().lock() {
            state.depth -= 1;
        }
    }
    pub(super) fn set_mouse_capture_callbacks_impl(
        &mut self,
        button: i32,
        callbacks: [u32; 7],
    ) {
        if let Ok(mut state) = capture_state().lock() {
            if button == 1 {
                state.right_callbacks = callbacks;
            } else {
                state.left_callbacks = callbacks;
            }
        }
    }
    pub(super) fn mouse_capture_poll_impl(&mut self) -> Option<HotspotEvent> {
        let x = self.mouse_x_impl();
        let y = self.mouse_y_impl();
        let now = self.clock_timestamp_ms;
        let left_down = self.key_live_held[INDEX_LEFT];
        let right_down = self.key_live_held[INDEX_RIGHT];
        let mask = (u32::from(self.take_pressed_edge(INDEX_PGUP)))
            | (u32::from(self.take_pressed_edge(INDEX_PGDN)) << 1)
            | (u32::from(self.take_pressed_edge(INDEX_AUX)) << 2);
        let mut state = capture_state().lock().ok()?;
        if state.depth <= 0 {
            return None;
        }
        let event = capture_step(
            &mut state,
            x,
            y,
            left_down,
            right_down,
            mask,
            now,
        );
        self.pointer_poll_generation = self.pointer_poll_generation.wrapping_add(1);
        event.map(|(callback_hash, args)| HotspotEvent {
            callback_hash,
            args,
        })
    }
    fn take_pressed_edge(&mut self, index: usize) -> bool {
        let active = self.key_live_pressed_ms[index] != 0
            || self.key_snapshot_pressed_ms[index] != 0;
        if active {
            self.key_live_pressed_ms[index] = 0;
            self.key_snapshot_pressed_ms[index] = 0;
        }
        active
    }
    pub(super) fn mouse_x_impl(&mut self) -> i32 {
        self.pointer_poll_generation = self.pointer_poll_generation.wrapping_add(1);
        self.logical_pointer_override
            .map(|position| position.0)
            .unwrap_or_else(|| self.mouse_pos.0.saturating_add(self.viewport_offset.0))
    }
    pub(super) fn mouse_y_impl(&mut self) -> i32 {
        self.pointer_poll_generation = self.pointer_poll_generation.wrapping_add(1);
        self.logical_pointer_override
            .map(|position| position.1)
            .unwrap_or_else(|| self.mouse_pos.1.saturating_add(self.viewport_offset.1))
    }
    /// 脚本轮询指针坐标（`$mouse_x`/`$mouse_y`）或引擎热区处理后的单调递增计数。
    pub fn pointer_poll_generation(&self) -> u64 {
        self.pointer_poll_generation
    }
    pub fn pointer_client_position(&self) -> (i32, i32) {
        self.mouse_pos
    }
    /// 判断指定逻辑坐标是否命中尚未进入 hover 态（`state == 0`）的热区。
    pub fn hotspot_hover_pending_at(&self, x: i32, y: i32) -> bool {
        let absolute = (
            x.saturating_add(self.viewport_offset.0),
            y.saturating_add(self.viewport_offset.1),
        );
        self.input_contexts.values().any(|state| {
            let relative = (
                absolute.0.saturating_sub(state.origin.0),
                absolute.1.saturating_sub(state.origin.1),
            );
            hotspot_hit(&state.hotspots, relative)
                .is_some_and(|index| state.hotspots[index].state == 0)
        })
    }
    pub(super) fn cursor_inside_impl(&mut self) -> bool {
        self.cursor_inside && self.mouse_x_impl() >= 0 && self.mouse_y_impl() >= 0
            && self.mouse_x_impl() < self.internal_w as i32
            && self.mouse_y_impl() < self.internal_h as i32
    }
    pub(super) fn set_viewport_offset_impl(&mut self, x: i32, y: i32) {
        self.viewport_offset = (x, y);
        self.render_dirty = true;
    }
    pub(super) fn scene_set_origin_impl(&mut self, x: i32, y: i32) {
        self.set_logical_pointer(x, y);
    }
    pub(super) fn warp_cursor_impl(&mut self, x: i32, y: i32) {
        let target = if x == -10_000 {
            self.saved_mouse_pos_before_warp.take().unwrap_or(self.mouse_pos)
        } else {
            self.saved_mouse_pos_before_warp.get_or_insert(self.mouse_pos);
            (
                x.saturating_sub(self.viewport_offset.0),
                y.saturating_sub(self.viewport_offset.1),
            )
        };
        self.logical_pointer_override = None;
        self.mouse_pos = target;
        self.pending_cursor_warp = Some(target);
    }
    fn set_logical_pointer(&mut self, x: i32, y: i32) {
        self.logical_pointer_override = (x != -10_000).then_some((x, y));
    }
    pub fn take_cursor_warp(&mut self) -> Option<(i32, i32)> {
        self.pending_cursor_warp.take()
    }
    pub fn take_cursor_visibility(&mut self) -> Option<bool> {
        self.cursor_visibility_dirty
            .then(|| {
                self.cursor_visibility_dirty = false;
                self.cursor_visible
            })
    }
    pub(super) fn cursor_show_or_hide_impl(&mut self, show: bool) -> bool {
        let was_visible = self.cursor_visible;
        self.cursor_visible = show;
        self.cursor_visibility_dirty = true;
        was_visible
    }
    pub(super) fn set_capslock_state_impl(&mut self, desired_on: bool) {
        self.capslock_on = desired_on;
    }
    pub(super) fn input_suppression_bypassed_impl(&mut self) -> bool {
        self.save_last_command_active
    }
    pub(super) fn input_is_held_or_recent_impl(&mut self, index: usize) -> bool {
        index < self.key_snapshot_held.len() && self.snapshot_index_active(index, 15)
    }
    pub(super) fn input_consume_recent_press_impl(&mut self, index: usize) {
        if index < self.key_snapshot_pressed_ms.len() {
            let _ = self.consume_snapshot_edge(index, 60);
        }
    }
    pub(super) fn set_native_mode_flags_impl(&mut self, bits: u8, special: bool) {
        self.native_mode_bits = bits & 0b111;
        self.native_mode_special = special;
    }
    pub(super) fn effect_skip_active_impl(&mut self) -> bool {
        self.native_mode_bits & 0b001 != 0 || self.native_mode_special
    }
    pub(super) fn set_click_suppression_mask_impl(&mut self, mask: i32) {
        self.click_suppression_mask = (mask as u8) & 0b111;
        self.click_suppression_remaining = 3;
    }
    pub(super) fn clear_mouse_button_buffer_impl(&mut self) {
        for index in [INDEX_LEFT, INDEX_RIGHT, INDEX_MIDDLE] {
            self.key_live_pressed_ms[index] = 0;
            self.key_snapshot_pressed_ms[index] = 0;
        }
        self.snapshot_button_edges = [false; 3];
        for state in self.input_contexts.values_mut() {
            state.button_latches = [false; 3];
            state.latch_generation = self.input_snapshot_generation;
        }
    }
    pub(super) fn trigger_middle_input_pulse_impl(&mut self) {
        self.set_live_index(INDEX_MIDDLE, true);
        self.set_live_index(INDEX_MIDDLE, false);
    }
    pub(super) fn key_modifier_mask_impl(&mut self) -> u32 {
        [INDEX_LEFT, INDEX_RIGHT, INDEX_MIDDLE, INDEX_PGUP, INDEX_PGDN]
            .into_iter()
            .enumerate()
            .fold(
                0,
                |mask, (bit, index)| {
                    mask | (u32::from(self.key_snapshot_held[index]) << bit)
                },
            )
    }
    pub(super) fn recent_key_event_mask_impl(&mut self, context_id: u32) -> u32 {
        let mut mask = u32::from(self.scheduler_button_latches_impl(context_id));
        if mask & 0b111 != 0 {
            self.clear_mouse_button_buffer_impl();
        }
        for (bit, index) in [(3, INDEX_PGUP), (4, INDEX_PGDN), (5, INDEX_AUX)] {
            if self.consume_snapshot_edge(index, 60) {
                mask |= 1 << bit;
            }
        }
        mask
    }
    pub(super) fn scheduler_button_latches_impl(&mut self, context_id: u32) -> u8 {
        let generation = self.input_snapshot_generation;
        let edges = self.snapshot_button_edges;
        let state = self.input_contexts.entry(context_id).or_default();
        if state.latch_generation != generation {
            state.latch_generation = generation;
            for (latched, edge) in state.button_latches.iter_mut().zip(edges) {
                *latched |= edge;
            }
        }
        state
            .button_latches
            .iter()
            .enumerate()
            .fold(0, |mask, (bit, &latched)| mask | (u8::from(latched) << bit))
    }
    pub(super) fn consume_scheduler_button_latches_impl(
        &mut self,
        context_id: u32,
        mask: u8,
    ) {
        let state = self.input_contexts.entry(context_id).or_default();
        for (bit, latched) in state.button_latches.iter_mut().enumerate() {
            if mask & (1 << bit) != 0 {
                *latched = false;
            }
        }
    }
    pub(super) fn four_key_wait_active_impl(&mut self) -> bool {
        [INDEX_AUX, INDEX_MIDDLE, INDEX_RIGHT, INDEX_LEFT]
            .into_iter()
            .any(|index| self.key_snapshot_held[index])
    }
    pub(super) fn movie_wait_event_flags_impl(&mut self, context_id: u32) -> u8 {
        self.scheduler_button_latches_impl(context_id)
    }
    pub(super) fn movie_wait_cancel_pressed_impl(&mut self) -> bool {
        self.snapshot_index_active(0x1B, 15)
            && self.snapshot_index_active(0x08, 15)
    }
    pub(super) fn clear_movie_wait_input_impl(&mut self, _context_id: u32) {
        self.clear_mouse_button_buffer_impl();
        for index in [0x1B, 0x08, INDEX_PGUP, INDEX_PGDN] {
            self.key_live_pressed_ms[index] = 0;
            self.key_snapshot_pressed_ms[index] = 0;
        }
    }
    pub(super) fn key_capslock_on_impl(&mut self) -> bool {
        self.capslock_on
    }
    pub(super) fn key_shift_pressed_impl(&mut self) -> bool {
        self.key_snapshot_held[0x10]
    }
    pub(super) fn add_hotspot_impl(
        &mut self,
        context_id: u32,
        frame_depth: usize,
        hotspot: Hotspot,
    ) {
        eprintln!(
            "[HOTSPOT] add ctx={} depth={} id={} rect=({},{},{},{}) callbacks=({:08X},{:08X},{:08X}) group={}",
            context_id, frame_depth, hotspot.id, hotspot.x, hotspot.y, hotspot.width,
            hotspot.height, hotspot.on_enter, hotspot.on_leave, hotspot.on_click, hotspot
            .group
        );
        self.input_contexts
            .entry(context_id)
            .or_default()
            .hotspots
            .push(HotspotRuntime {
                hotspot,
                state: 0,
                created_frame_depth: frame_depth,
                keyboard_marked: false,
            });
    }
    pub(super) fn set_frame_input_callbacks_impl(
        &mut self,
        context_id: u32,
        frame_depth: usize,
        callbacks: FrameInputCallbacks,
    ) {
        self
            .input_contexts
            .entry(context_id)
            .or_default()
            .frames
            .entry(frame_depth)
            .or_default()
            .callbacks = callbacks;
        eprintln!(
            "[HOTSPOT] set_frame_callbacks ctx={} depth={} a=0x{:X} b=0x{:X} c=0x{:X} key=0x{:X}",
            context_id, frame_depth, callbacks.event_a, callbacks.event_b, callbacks
            .event_c, callbacks.key_event
        );
    }
    pub(super) fn set_hotspot_origin_impl(&mut self, context_id: u32, x: i32, y: i32) {
        self.input_contexts.entry(context_id).or_default().origin = (x, y);
        eprintln!("[HOTSPOT] set_origin ctx={} ({},{})", context_id, x, y);
    }
    pub(super) fn hotspot_process_impl(
        &mut self,
        context_id: u32,
        frame_depth: usize,
    ) -> Option<HotspotEvent> {
        let mut button_latches = self.take_context_button_latches(context_id);
        let direction = std::mem::take(&mut self.last_key_down);
        let pointer_moved = self.pointer_moved_since_keyboard;
        let now = self.clock_timestamp_ms;
        button_latches[0]
            |= self
                .prepare_hotspot_keyboard(
                    context_id,
                    frame_depth,
                    direction,
                    pointer_moved,
                    now,
                );
        let absolute = (self.mouse_x_impl(), self.mouse_y_impl());
        let (origin, callbacks) = {
            let state = self.input_contexts.entry(context_id).or_default();
            (
                state.origin,
                state
                    .frames
                    .get(&frame_depth)
                    .map(|frame| frame.callbacks)
                    .unwrap_or(FrameInputCallbacks {
                        event_a: 0,
                        event_b: 0,
                        event_c: 0,
                        key_event: 0,
                    }),
            )
        };
        let relative = (
            absolute.0.saturating_sub(origin.0),
            absolute.1.saturating_sub(origin.1),
        );
        if callbacks.key_event != 0 {
            let mut mask = 0u32;
            for (bit, index) in [
                (0, INDEX_PGUP),
                (1, INDEX_PGDN),
                (2, INDEX_AUX),
                (3, INDEX_UP),
                (4, INDEX_DOWN),
            ] {
                if self.consume_snapshot_edge(index, 60) {
                    mask |= 1 << bit;
                }
            }
            if mask != 0 {
                return Some(HotspotEvent {
                    callback_hash: callbacks.key_event,
                    args: vec![mask as i32, absolute.1, absolute.0],
                });
            }
        }
        let hit = self
            .input_contexts
            .get(&context_id)
            .and_then(|state| hotspot_hit(&state.hotspots, relative));
        if button_latches[0] {
            let clicked = self
                .input_contexts
                .get(&context_id)
                .and_then(|state| {
                    state
                        .hotspots
                        .iter()
                        .enumerate()
                        .find_map(|(index, node)| {
                            (node.created_frame_depth >= frame_depth && node.state == 1)
                                .then_some(index)
                        })
                });
            if let Some(index) = clicked {
                let state = self.input_contexts.get_mut(&context_id).unwrap();
                let node = &mut state.hotspots[index];
                node.state = 2;
                let event = hotspot_node_event(node.hotspot, node.hotspot.on_click);
                self.set_logical_pointer(-10_000, -10_000);
                if event.is_some() {
                    return event;
                }
            } else if callbacks.event_a != 0 {
                self.set_logical_pointer(-10_000, -10_000);
                return Some(HotspotEvent {
                    callback_hash: callbacks.event_a,
                    args: vec![relative.1, relative.0],
                });
            }
        }
        for (latched, callback) in [
            (button_latches[1], callbacks.event_b),
            (button_latches[2], callbacks.event_c),
        ] {
            if latched && callback != 0 {
                self.set_logical_pointer(-10_000, -10_000);
                return Some(HotspotEvent {
                    callback_hash: callback,
                    args: vec![relative.1, relative.0],
                });
            }
        }
        let state = self.input_contexts.entry(context_id).or_default();
        for (index, node) in state.hotspots.iter_mut().enumerate() {
            if node.state >= 1 && Some(index) != hit {
                node.state = 0;
                if pointer_moved {
                    state.frames.entry(frame_depth).or_default().keyboard_selected = None;
                }
                return hotspot_node_event(node.hotspot, node.hotspot.on_leave);
            }
        }
        if state.hotspots.iter().any(|node| node.state > 0) {
            return None;
        }
        if let Some(index) = hit {
            let node = &mut state.hotspots[index];
            if node.created_frame_depth >= frame_depth {
                let group = node.hotspot.group;
                node.state = 1;
                let frame = state.frames.entry(frame_depth).or_default();
                frame.keyboard_selected = Some(index);
                frame.keyboard_anchor = (group != 0).then_some(index);
                return hotspot_node_event(node.hotspot, node.hotspot.on_enter);
            }
        }
        None
    }
    pub(super) fn deliver_input_impl(&mut self, input: Input) {
        vm::text_trace!(
            "[HOST] INPUT_DELIVER now={} event={input:?}", self.clock_timestamp_ms
        );
        match input {
            Input::Click { x, y } => {
                self.logical_pointer_override = None;
                self.mouse_pos = (x, y);
                self.cursor_inside = true;
                self.pointer_moved_since_keyboard = true;
                self.set_live_index(INDEX_LEFT, true);
                self.set_live_index(INDEX_LEFT, false);
            }
            Input::PointerMove { x, y } => {
                self.logical_pointer_override = None;
                if self.mouse_pos != (x, y) {
                    self.pointer_moved_since_keyboard = true;
                }
                self.mouse_pos = (x, y);
                self.cursor_inside = true;
            }
            Input::PointerButton { button, pressed, x, y } => {
                self.logical_pointer_override = None;
                self.mouse_pos = (x, y);
                self.cursor_inside = true;
                self.pointer_moved_since_keyboard = true;
                let index = match button {
                    PointerButton::Left => INDEX_LEFT,
                    PointerButton::Right => INDEX_RIGHT,
                    PointerButton::Middle => INDEX_MIDDLE,
                };
                self.set_live_index(index, pressed);
            }
            Input::Key { virtual_key, pressed } => self.deliver_key(virtual_key, pressed),
            Input::Wheel { up } => {
                self.stamp_live_edge(if up { INDEX_PGUP } else { INDEX_PGDN });
            }
            Input::Focused(focused) => {
                if !focused {
                    self.key_live_held.fill(false);
                }
            }
            Input::PointerInside(inside) => {
                self.cursor_inside = inside;
            }
            Input::Select(_) | Input::Tick | Input::Quit => {}
        }
    }
    pub(super) fn script_reset_impl(&mut self, context_id: u32, frame_depth: usize) {
        self.pointer_moved_since_keyboard = true;
        let generation = self.input_snapshot_generation;
        let state = self.input_contexts.entry(context_id).or_default();
        let old_latches = state.button_latches;
        state.hotspots.clear();
        state.origin = (0, 0);
        state.button_latches = [false; 3];
        state.latch_generation = generation;
        state.navigation_reset_ms = self.clock_timestamp_ms;
        if let Some(frame) = state.frames.get_mut(&frame_depth) {
            frame.callbacks.event_a = 0;
            frame.callbacks.event_b = 0;
            frame.callbacks.event_c = 0;
            frame.keyboard_selected = None;
            frame.keyboard_anchor = None;
        }
        vm::text_trace!(
            "[HOST] SCRIPT_RESET ctx=0x{context_id:08X} depth={frame_depth} generation={generation} old_latches={old_latches:?}"
        );
        eprintln!("[SCENE] script_reset ctx={context_id} depth={frame_depth}");
    }
    pub(super) fn snapshot_input_impl(&mut self) {
        // 输入按上一帧的时钟打点；单帧超过 60ms（低帧率、加载卡顿）时，按下沿会在首次采样前
        // 就过期而整次丢失。因此有效期从首次采样算起，保证每次按下至少被观测一次。
        let sampled_at = self.clock_timestamp_ms.max(1);
        for (unsampled, pressed_ms) in self
            .key_live_unsampled
            .iter_mut()
            .zip(self.key_live_pressed_ms.iter_mut())
        {
            if std::mem::take(unsampled) && *pressed_ms != 0 {
                *pressed_ms = sampled_at;
            }
        }
        self.key_snapshot_held = self.key_live_held;
        self.key_snapshot_pressed_ms = self.key_live_pressed_ms;
        self.input_snapshot_generation = self.input_snapshot_generation.wrapping_add(1);
        self.snapshot_button_edges = [INDEX_LEFT, INDEX_RIGHT, INDEX_MIDDLE]
            .map(|index| {
                let active = self.snapshot_edge_recent(index, 60);
                if active {
                    self.key_live_pressed_ms[index] = 0;
                }
                active
            });
        if self.snapshot_button_edges.iter().any(|edge| *edge) {
            vm::text_trace!(
                "[HOST] INPUT_SNAPSHOT generation={} edges={:?} now={}", self
                .input_snapshot_generation, self.snapshot_button_edges, self
                .clock_timestamp_ms
            );
        }
        for state in self.input_contexts.values_mut() {
            state.latch_generation = self.input_snapshot_generation;
            for (latched, edge) in state
                .button_latches
                .iter_mut()
                .zip(self.snapshot_button_edges)
            {
                *latched |= edge;
            }
        }
    }
    fn deliver_key(&mut self, virtual_key: u8, pressed: bool) {
        if KEYBOARD_DISABLED.load(Ordering::Relaxed) {
            return;
        }
        let was_held = self.key_live_held[virtual_key as usize];
        if pressed {
            self.last_key_down = virtual_key;
            if !native_pointer_activity_whitelisted(virtual_key) {
                self.pointer_moved_since_keyboard = false;
            }
            if virtual_key == 0x14 && !was_held {
                self.capslock_on = !self.capslock_on;
            }
        }
        if virtual_key == 0x09 {
            if pressed {
                if self.key_live_held[0x10] {
                    self.set_live_index(129, true);
                    self.set_live_index(134, true);
                } else {
                    self.set_live_index(128, true);
                    self.set_live_index(135, true);
                }
            } else {
                for index in [128, 129, 134, 135] {
                    self.set_live_index(index, false);
                }
            }
        }
        let mapping = native_key_mapping_mask(virtual_key);
        for (bit, index) in [
            (0x001, virtual_key as usize),
            (0x002, INDEX_LEFT),
            (0x004, INDEX_RIGHT),
            (0x008, INDEX_UP),
            (0x010, INDEX_DOWN),
            (0x020, 134),
            (0x040, 135),
            (0x080, INDEX_MIDDLE),
            (0x100, INDEX_AUX),
        ] {
            if mapping & bit != 0 {
                self.set_live_index(index, pressed);
            }
        }
    }
    fn set_live_index(&mut self, index: usize, pressed: bool) {
        let mut click_suppressed = false;
        if pressed && matches!(index, INDEX_LEFT | INDEX_RIGHT | INDEX_MIDDLE) {
            let now = self.clock_timestamp_ms;
            if index == INDEX_LEFT && self.click_suppression_mask & 0b001 != 0 {
                let within_window = now
                    .wrapping_sub(self.click_suppression_last_ms)
                    .wrapping_abs() < CLICK_DEBOUNCE_MS;
                if within_window && self.click_suppression_remaining > 0 {
                    self.click_suppression_remaining -= 1;
                    click_suppressed = true;
                } else {
                    self.click_suppression_mask = 0;
                }
            }
            if !click_suppressed {
                self.click_suppression_last_ms = now;
            }
        }
        self.key_live_held[index] = pressed;
        if pressed && !click_suppressed {
            self.stamp_live_edge(index);
        }
    }
    fn stamp_live_edge(&mut self, index: usize) {
        self.key_live_unsampled[index] = true;
        self.key_live_pressed_ms[index] = if self.clock_timestamp_ms == 0 {
            1
        } else {
            self.clock_timestamp_ms
        };
    }
    fn snapshot_edge_recent(&self, index: usize, window_ms: i32) -> bool {
        let timestamp = self.key_snapshot_pressed_ms[index];
        timestamp != 0
            && self.clock_timestamp_ms.wrapping_sub(timestamp).wrapping_abs() < window_ms
    }
    fn snapshot_index_active(&self, index: usize, window_ms: i32) -> bool {
        self.key_snapshot_held[index] || self.snapshot_edge_recent(index, window_ms)
    }
    fn consume_snapshot_edge(&mut self, index: usize, window_ms: i32) -> bool {
        let active = self.snapshot_edge_recent(index, window_ms);
        if active {
            self.key_live_pressed_ms[index] = 0;
            self.key_snapshot_pressed_ms[index] = 0;
        }
        active
    }
    fn take_context_button_latches(&mut self, context_id: u32) -> [bool; 3] {
        let generation = self.input_snapshot_generation;
        let edges = self.snapshot_button_edges;
        let state = self.input_contexts.entry(context_id).or_default();
        if state.latch_generation != generation {
            state.latch_generation = generation;
            for (latched, edge) in state.button_latches.iter_mut().zip(edges) {
                *latched |= edge;
            }
        }
        std::mem::take(&mut state.button_latches)
    }
    fn prepare_hotspot_keyboard(
        &mut self,
        context_id: u32,
        frame_depth: usize,
        key: u8,
        pointer_moved: bool,
        now: i32,
    ) -> bool {
        let gate_open = now
            .wrapping_sub(
                self.input_contexts.entry(context_id).or_default().navigation_reset_ms,
            )
            .wrapping_abs() >= 400 && !pointer_moved;
        if !gate_open {
            for node in &mut self.input_contexts.entry(context_id).or_default().hotspots
            {
                node.keyboard_marked = false;
            }
            return false;
        }
        self.restore_keyboard_selection(context_id, frame_depth);
        self.apply_hotspot_navigation(context_id, frame_depth, key, now);
        let absolute = (self.mouse_x_impl(), self.mouse_y_impl());
        let group = if key != 0 {
            i32::from(key)
        } else {
            let state = self.input_contexts.entry(context_id).or_default();
            let relative = (
                absolute.0.saturating_sub(state.origin.0),
                absolute.1.saturating_sub(state.origin.1),
            );
            let mut group = 0;
            for node in &mut state.hotspots {
                if !node.keyboard_marked {
                    continue;
                }
                if hotspot_contains(node.hotspot, relative) {
                    group = node.hotspot.group;
                } else {
                    node.keyboard_marked = false;
                }
            }
            group
        };
        if group == 0 {
            return false;
        }
        let (target, forced_click) = {
            let state = self.input_contexts.entry(context_id).or_default();
            let mut target = None;
            let mut forced_click = false;
            for (index, node) in state.hotspots.iter_mut().enumerate() {
                if node.hotspot.group == group {
                    target = Some(index);
                    forced_click |= node.state != 0;
                    node.keyboard_marked = true;
                }
            }
            if let Some(target) = target {
                let frame = state.frames.entry(frame_depth).or_default();
                frame.keyboard_selected = Some(target);
                frame.keyboard_anchor = None;
            }
            (target, forced_click)
        };
        if let Some(index) = target {
            let hotspot = self.input_contexts[&context_id].hotspots[index].hotspot;
            self.set_logical_pointer(
                hotspot.x + hotspot.width / 2,
                hotspot.y + hotspot.height / 2,
            );
        }
        forced_click
    }
    fn restore_keyboard_selection(&mut self, context_id: u32, frame_depth: usize) {
        let (selected, logical) = {
            let state = self.input_contexts.entry(context_id).or_default();
            let frame = state.frames.entry(frame_depth).or_default();
            let selected = frame
                .keyboard_selected
                .or(frame.keyboard_anchor)
                .or_else(|| {
                    state.hotspots.iter().position(|node| node.hotspot.group != 0)
                });
            frame.keyboard_selected = selected;
            if frame.keyboard_anchor.is_none() {
                frame.keyboard_anchor = selected;
            }
            let logical = selected
                .map(|index| {
                    let hotspot = state.hotspots[index].hotspot;
                    (
                        hotspot.x + state.origin.0 + hotspot.width / 2,
                        hotspot.y + state.origin.1 + hotspot.height / 2,
                    )
                });
            (selected, logical)
        };
        if selected.is_some() {
            let logical = logical.unwrap();
            self.set_logical_pointer(logical.0, logical.1);
        }
    }
    fn apply_hotspot_navigation(
        &mut self,
        context_id: u32,
        frame_depth: usize,
        direction: u8,
        now: i32,
    ) {
        if !matches!(direction, 0x25..= 0x28 | 0x62 | 0x64 | 0x66 | 0x68) {
            return;
        }
        let state = self.input_contexts.entry(context_id).or_default();
        if now.wrapping_sub(state.navigation_reset_ms).wrapping_abs() < 400 {
            return;
        }
        let frame = state.frames.entry(frame_depth).or_default();
        let current = frame
            .keyboard_selected
            .or(frame.keyboard_anchor)
            .or_else(|| {
                state.hotspots.iter().position(|node| node.hotspot.group != 0)
            });
        let Some(current) = current else {
            return;
        };
        let current_hotspot = state.hotspots[current].hotspot;
        let candidate = navigation_candidate(
            &state.hotspots,
            current_hotspot,
            direction,
        );
        let Some(candidate) = candidate else {
            return;
        };
        let frame = state.frames.entry(frame_depth).or_default();
        frame.keyboard_selected = Some(candidate);
        frame.keyboard_anchor = Some(candidate);
        let hotspot = state.hotspots[candidate].hotspot;
        let logical = (
            hotspot.x + state.origin.0 + hotspot.width / 2,
            hotspot.y + state.origin.1 + hotspot.height / 2,
        );
        self.set_logical_pointer(logical.0, logical.1);
    }
}
fn capture_step(
    state: &mut CaptureState,
    x: i32,
    y: i32,
    left_down: bool,
    right_down: bool,
    key_mask: u32,
    now: i32,
) -> Option<(u32, Vec<i32>)> {
    state.x = x;
    state.y = y;
    let moved = x != state.last_x || y != state.last_y;
    update_capture_down(&mut state.left, left_down, x, y, now);
    update_capture_down(&mut state.right, right_down, x, y, now);
    if state.left.down && state.right.down {
        state.cancelled = true;
        state.left.down = false;
        state.right.down = false;
    }
    let left_flag = i32::from(state.left.down);
    let right_flag = i32::from(state.right.down);
    let mut result: Option<(u32, Vec<i32>)> = None;
    let mut queue = |hash: u32, args: Vec<i32>| {
        if result.is_none() && hash != 0 {
            result = Some((hash, args));
        }
    };
    if key_mask != 0 {
        queue(state.callbacks[2], vec![x, y, key_mask as i32]);
    }
    if state.cancelled {
        let origin_x = state.left.prev_press_x;
        let origin_y = state.left.prev_press_y;
        if state.left.prev_drag {
            queue(state.left_callbacks[6], vec![origin_x, origin_y]);
        }
        if state.right.prev_drag {
            queue(state.right_callbacks[6], vec![origin_x, origin_y]);
        }
        state.left = CaptureButtonState::default();
        state.right = CaptureButtonState::default();
        state.cancelled = false;
        state.x = 0;
        state.y = 0;
        state.last_x = 0;
        state.last_y = 0;
    } else {
        let left_callbacks = state.left_callbacks;
        let right_callbacks = state.right_callbacks;
        queue_capture_button(
            &mut state.left,
            &left_callbacks,
            x,
            y,
            now,
            &mut queue,
        );
        queue_capture_button(
            &mut state.right,
            &right_callbacks,
            x,
            y,
            now,
            &mut queue,
        );
        if moved {
            queue(state.callbacks[1], vec![x, y, left_flag, right_flag]);
        }
        queue(state.callbacks[0], vec![x, y, left_flag, right_flag]);
    }
    state.last_x = x;
    state.last_y = y;
    result
}
fn update_capture_down(
    button: &mut CaptureButtonState,
    down: bool,
    x: i32,
    y: i32,
    now: i32,
) {
    if down && !button.down {
        let double = button.pending_click_ms.is_some_and(|pending| {
            now.wrapping_sub(pending).wrapping_abs() <= 250
                && (x - button.pending_click_x).abs().max(
                    (y - button.pending_click_y).abs(),
                ) <= 8
        });
        button.press_x = x;
        button.press_y = y;
        button.down = true;
        button.release_pending = false;
        button.drag = false;
        button.double = double;
        if !double {
            button.pending_click_ms = Some(now);
            button.pending_click_x = x;
            button.pending_click_y = y;
        }
    } else if !down && button.down {
        button.release_pending = true;
    }
}
fn queue_capture_button(
    button: &mut CaptureButtonState,
    callbacks: &[u32; 7],
    x: i32,
    y: i32,
    now: i32,
    queue: &mut impl FnMut(u32, Vec<i32>),
) {
    if button.down && !button.prev_down {
        queue(callbacks[0], vec![x, y]);
    }
    if button.double {
        queue(callbacks[2], vec![x, y]);
        button.double = false;
        button.pending_click_ms = None;
        button.double_held = true;
    } else if let Some(pending) = button.pending_click_ms {
        let moved = (x - button.press_x).abs().max((y - button.press_y).abs()) > 8;
        if moved || now.wrapping_sub(pending).wrapping_abs() > 250 {
            if button.down {
                button.drag = true;
            } else {
                queue(callbacks[1], vec![button.press_x, button.press_y]);
            }
            button.pending_click_ms = None;
        }
    }
    if button.drag {
        if button.prev_drag {
            queue(callbacks[4], vec![x, y]);
        } else {
            queue(callbacks[3], vec![button.press_x, button.press_y]);
        }
    }
    if button.drag_ended {
        queue(callbacks[5], vec![x, y]);
        button.drag_ended = false;
    }
    button.prev_down = button.down;
    button.prev_drag = button.drag;
    button.prev_press_x = button.press_x;
    button.prev_press_y = button.press_y;
    if button.release_pending {
        button.release_pending = false;
        button.down = false;
        if button.drag {
            button.drag_ended = true;
            button.drag = false;
        }
        if button.double_held {
            button.double_held = false;
            button.pending_click_ms = None;
        }
    }
}
pub(super) fn native_key_mapping_mask(virtual_key: u8) -> u16 {
    match virtual_key {
        0x0D | 0x20 | 0x58 => 0x003,
        0x10 | 0x11 | 0x14 => 0x081,
        0x1B | 0x23 | 0x2D | 0x2E | 0x5A | 0x60 => 0x005,
        0x25 | 0x66 => 0x041,
        0x26 | 0x68 => 0x009,
        0x27 | 0x64 => 0x021,
        0x28 | 0x62 => 0x011,
        0x05
        | 0x08
        | 0x09
        | 0x0C
        | 0x17
        | 0x21
        | 0x22
        | 0x24
        | 0x2F
        | 0x30..=0x38
        | 0x40..=0x57
        | 0x59
        | 0x61
        | 0x63
        | 0x65
        | 0x67
        | 0x69..=0x6F
        | 0x90
        | 0x91 => 0x001,
        _ => 0,
    }
}
pub(super) fn native_pointer_activity_whitelisted(virtual_key: u8) -> bool {
    matches!(virtual_key, 0x10 | 0x11 | 0x20 | 0x70..= 0x87)
}
fn hotspot_hit(nodes: &[HotspotRuntime], point: (i32, i32)) -> Option<usize> {
    nodes.iter().position(|node| hotspot_contains(node.hotspot, point))
}
fn hotspot_contains(hotspot: Hotspot, point: (i32, i32)) -> bool {
    let x = i64::from(point.0);
    let y = i64::from(point.1);
    let left = i64::from(hotspot.x);
    let top = i64::from(hotspot.y);
    let right = left + i64::from(hotspot.width.max(0));
    let bottom = top + i64::from(hotspot.height.max(0));
    x >= left && x < right && y >= top && y < bottom
}
fn hotspot_node_event(hotspot: Hotspot, callback_hash: u32) -> Option<HotspotEvent> {
    (callback_hash != 0)
        .then(|| HotspotEvent {
            callback_hash,
            args: vec![hotspot.height, hotspot.width, hotspot.y, hotspot.x, hotspot.id,],
        })
}
fn navigation_candidate(
    nodes: &[HotspotRuntime],
    current: Hotspot,
    direction: u8,
) -> Option<usize> {
    let horizontal = matches!(direction, 0x25 | 0x27 | 0x64 | 0x66);
    let negative = matches!(direction, 0x25 | 0x26 | 0x64 | 0x68);
    let current_primary = if horizontal { current.x } else { current.y };
    let current_cross = if horizontal { current.y } else { current.x };
    let current_cross_size = if horizontal { current.height } else { current.width };
    let choose = |require_overlap: bool| {
        nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.hotspot.group != 0 && node.hotspot.id != current.id)
            .filter_map(|(index, node)| {
                let candidate = node.hotspot;
                let primary = if horizontal { candidate.x } else { candidate.y };
                let distance = if negative {
                    current_primary - primary
                } else {
                    primary - current_primary
                };
                if distance <= 0 || distance >= 9_999
                    || (!require_overlap && distance <= 16)
                {
                    return None;
                }
                if require_overlap {
                    let cross = if horizontal { candidate.y } else { candidate.x };
                    let cross_size = if horizontal {
                        candidate.height
                    } else {
                        candidate.width
                    };
                    let overlap = (current_cross + current_cross_size)
                        .min(cross + cross_size) - current_cross.max(cross);
                    if overlap <= current_cross_size / 2 && overlap <= cross_size / 2 {
                        return None;
                    }
                }
                Some((distance, index))
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, index)| index)
    };
    choose(true).or_else(|| choose(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_host() -> EngineHost {
        let vfs = crate::vfs::Vfs::from_memory(Vec::new()).expect("memory vfs");
        EngineHost::new(vfs)
    }
    fn press(host: &mut EngineHost, button: PointerButton, pressed: bool) {
        host.deliver_input(Input::PointerButton {
            button,
            pressed,
            x: 10,
            y: 20,
        });
    }
    fn key(host: &mut EngineHost, virtual_key: u8, pressed: bool) {
        host.deliver_input(Input::Key {
            virtual_key,
            pressed,
        });
    }
    #[test]
    fn click_debounce_matches_350ms_window_and_three_suppressions() {
        let mut host = test_host();
        assert_eq!(host.click_suppression_last_ms, NO_LAST_CLICK_MS);
        host.clock_timestamp_ms = 100;
        host.set_click_suppression_mask_impl(1);
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.click_suppression_mask, 0);
        assert_eq!(host.click_suppression_last_ms, 100);
        assert_ne!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        press(&mut host, PointerButton::Left, false);

        host.clock_timestamp_ms = 200;
        host.key_live_pressed_ms[INDEX_LEFT] = 0;
        host.set_click_suppression_mask_impl(1);
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        assert!(host.key_live_held[INDEX_LEFT]);
        assert_eq!(host.click_suppression_remaining, 2);
        assert_eq!(host.click_suppression_last_ms, 100);
        press(&mut host, PointerButton::Left, false);
        host.clock_timestamp_ms = 220;
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        assert_eq!(host.click_suppression_remaining, 1);
        press(&mut host, PointerButton::Left, false);
        host.clock_timestamp_ms = 240;
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        assert_eq!(host.click_suppression_remaining, 0);
        press(&mut host, PointerButton::Left, false);
        host.clock_timestamp_ms = 260;
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.click_suppression_mask, 0);
        assert_ne!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        assert_eq!(host.click_suppression_last_ms, 260);

        host.clock_timestamp_ms = 700;
        host.set_click_suppression_mask_impl(1);
        host.deliver_input(Input::PointerButton {
            button: PointerButton::Right,
            pressed: true,
            x: 10,
            y: 20,
        });
        assert_ne!(host.key_live_pressed_ms[INDEX_RIGHT], 0);
        assert_eq!(host.click_suppression_last_ms, 700);
        assert_eq!(host.click_suppression_mask, 1);
        host.deliver_input(Input::PointerButton {
            button: PointerButton::Right,
            pressed: false,
            x: 10,
            y: 20,
        });
        host.clock_timestamp_ms = 900;
        host.key_live_pressed_ms[INDEX_LEFT] = 0;
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        assert_eq!(host.click_suppression_remaining, 2);

        host.clock_timestamp_ms = 1500;
        host.set_click_suppression_mask_impl(1);
        host.key_live_pressed_ms[INDEX_LEFT] = 0;
        press(&mut host, PointerButton::Left, true);
        assert_eq!(host.click_suppression_mask, 0);
        assert_ne!(host.key_live_pressed_ms[INDEX_LEFT], 0);
    }
    #[test]
    fn held_masks_ignore_recent_edges() {
        let mut host = test_host();
        host.clock_timestamp_ms = 500;
        key(&mut host, 0x21, true);
        host.snapshot_input_impl();
        key(&mut host, 0x21, false);
        assert_eq!(host.key_modifier_mask_impl() & (1 << 3), 1 << 3);
        host.snapshot_input_impl();
        assert_eq!(host.key_modifier_mask_impl() & (1 << 3), 0);

        press(&mut host, PointerButton::Left, true);
        host.snapshot_input_impl();
        assert!(host.four_key_wait_active_impl());
        press(&mut host, PointerButton::Left, false);
        host.snapshot_input_impl();
        assert!(!host.four_key_wait_active_impl());
    }
    #[test]
    fn press_edge_survives_slow_frame_until_first_snapshot() {
        for button in [PointerButton::Left, PointerButton::Right] {
            let latch = usize::from(button == PointerButton::Right);
            let mut host = test_host();
            host.clock_timestamp_ms = 1_000;
            press(&mut host, button, true);
            // 下一帧才采样，已超过 60ms 有效期。
            host.clock_timestamp_ms = 1_500;
            host.snapshot_input_impl();
            assert!(host.snapshot_button_edges[latch]);
            press(&mut host, button, false);
            // 只计一次，不会在后续快照里重复触发。
            host.clock_timestamp_ms = 1_510;
            host.snapshot_input_impl();
            assert!(!host.snapshot_button_edges[latch]);
        }
        // 键盘沿：首次采样后仍按 60ms 过期。
        let mut host = test_host();
        host.clock_timestamp_ms = 1_000;
        key(&mut host, 0x21, true);
        host.clock_timestamp_ms = 1_200;
        host.snapshot_input_impl();
        assert!(host.snapshot_edge_recent(INDEX_PGUP, 60));
        host.clock_timestamp_ms = 1_270;
        host.snapshot_input_impl();
        assert!(!host.snapshot_edge_recent(INDEX_PGUP, 60));
    }
    #[test]
    fn mouse_click_buffer_is_consumed_once() {
        let mut host = test_host();
        host.clock_timestamp_ms = 1000;
        press(&mut host, PointerButton::Left, true);
        host.snapshot_input_impl();
        assert_eq!(host.recent_key_event_mask_impl(42) & 0b111, 0b001);
        assert_eq!(host.recent_key_event_mask_impl(42) & 0b111, 0);
        assert_eq!(host.key_snapshot_pressed_ms[INDEX_LEFT], 0);
        assert!(host
            .input_contexts
            .values()
            .all(|state| state.button_latches == [false; 3]));
    }
    #[test]
    fn movie_wait_cancel_is_escape_backspace_chord() {
        let mut host = test_host();
        host.clock_timestamp_ms = 100;
        key(&mut host, 0x1B, true);
        host.snapshot_input_impl();
        assert!(!host.movie_wait_cancel_pressed_impl());
        key(&mut host, 0x08, true);
        host.snapshot_input_impl();
        assert!(host.movie_wait_cancel_pressed_impl());
        press(&mut host, PointerButton::Left, true);
        host.snapshot_input_impl();
        assert_eq!(host.movie_wait_event_flags_impl(7) & 0b111, 0b001);
        host.clear_movie_wait_input_impl(7);
        assert_eq!(host.key_snapshot_pressed_ms[0x1B], 0);
        assert_eq!(host.key_snapshot_pressed_ms[0x08], 0);
        assert_eq!(host.key_live_pressed_ms[INDEX_LEFT], 0);
        assert_eq!(host.snapshot_button_edges, [false; 3]);
        assert_eq!(host.movie_wait_event_flags_impl(7) & 0b111, 0);
    }
}
