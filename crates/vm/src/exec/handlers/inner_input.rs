use crate::exec::WaitDeadline;
use crate::host::Host;
use crate::host::{FrameInputCallbacks, Hotspot, HotspotEvent, MoviePlayback};
use crate::value::Value;
use super::inner::InnerOutcome;
pub(super) const HASHES: &[u32] = &[
    0x008ACBC0, 0x1204D7E8, 0xF63CB36C, 0xD6C3BBAC, 0x171AEE22,
    0x2075C300, 0x892E9B20, 0xB7E3E81C, 0x3670B283, 0x3C84073C,
    0x72DB7ABF, 0x929A367D, 0xD4590BD3, 0xEFD49BC9, 0x3A3BFB29,
    0xA7C6E918, 0xD538F7B5, 0xF8D18340, 0xA909A32A, 0xAF6571AB,
    0x18423EAA, 0x6F5689E4, 0x78A31C03, 0xA79731A2, 0xD14A4D9C,
    0x05B1A6E8, 0x163C0878, 0x50846AD3, 0x80F94706, 0xAD0F8767,
    0xD215E29A, 0xD34E9B28, 0xD5999D46, 0xEADD9484,
];
impl crate::exec::Vm {
    pub(super) fn handle_inner_input<H: Host>(
        &mut self,
        hash: u32,
        count: usize,
        has_retval: bool,
        host: &mut H,
        args: &[Value],
    ) -> Option<Result<InnerOutcome, crate::exec::VmError>> {
        match hash {
            0xB7E3E81C => {
                let mask = top_int(args, count, 0).unwrap_or(1);
                host.set_click_suppression_mask(mask);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x008ACBC0 => {
                let now = host.get_timestamp();
                let Some(frame) = self.frames.last_mut() else {
                    return Some(Err(crate::exec::VmError::Exit));
                };
                let newly_armed = matches!(frame.wait_deadline, WaitDeadline::None);
                if let WaitDeadline::At(deadline) = frame.wait_deadline {
                    let wrapped_distance = now.wrapping_sub(deadline).unsigned_abs();
                    if now < deadline && wrapped_distance <= 0x0293_2E00 {
                        return Some(Ok(InnerOutcome::Waiting));
                    }
                }
                let mask = if self.input_suppressed && !host.input_suppression_bypassed()
                {
                    0
                } else {
                    host.recent_key_event_mask(self.active_function_id) & 0x3f
                };
                if mask == 0 {
                    if newly_armed {
                        crate::text_trace!(
                            "[VM] INPUT_WAIT_MASK_ARM ctx=0x{:08X} now={now}", self
                            .active_function_id
                        );
                    }
                    frame.wait_deadline = WaitDeadline::At(now.wrapping_add(1));
                    return Some(Ok(InnerOutcome::Waiting));
                }
                crate::text_trace!(
                    "[VM] INPUT_WAIT_MASK_DONE ctx=0x{:08X} now={now} mask=0b{mask:06b}",
                    self.active_function_id
                );
                frame.wait_deadline = WaitDeadline::None;
                self.stack.push(Value::int(mask as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x1204D7E8 => {
                let now = host.get_timestamp();
                let Some(frame) = self.frames.last_mut() else {
                    return Some(Err(crate::exec::VmError::Exit));
                };
                let newly_armed = matches!(frame.wait_deadline, WaitDeadline::None);
                if let WaitDeadline::At(deadline) = frame.wait_deadline {
                    let wrapped_distance = now.wrapping_sub(deadline).unsigned_abs();
                    if now < deadline && wrapped_distance <= 0x0293_2E00 {
                        return Some(Ok(InnerOutcome::Waiting));
                    }
                }
                let active = !self.input_suppressed || host.input_suppression_bypassed();
                if active && host.four_key_wait_active() {
                    if newly_armed {
                        crate::text_trace!(
                            "[VM] INPUT_WAIT_RELEASE_ARM ctx=0x{:08X} now={now}", self
                            .active_function_id
                        );
                    }
                    frame.wait_deadline = WaitDeadline::At(now.wrapping_add(1));
                    return Some(Ok(InnerOutcome::Waiting));
                }
                crate::text_trace!(
                    "[VM] INPUT_WAIT_RELEASE_DONE ctx=0x{:08X} now={now}", self
                    .active_function_id
                );
                frame.wait_deadline = WaitDeadline::None;
                host.clear_mouse_click_buffer();
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD6C3BBAC => {
                let playing = host.movie_is_playing();
                self.stack.push(Value::int(i32::from(playing)));
                Some(Ok(InnerOutcome::Normal))
            }
            0xF63CB36C => {
                let now = host.get_timestamp();
                let context_id = self.active_function_id;
                let Some(frame) = self.frames.last_mut() else {
                    return Some(Err(crate::exec::VmError::Exit));
                };
                if let WaitDeadline::At(deadline) = frame.wait_deadline {
                    let wrapped_distance = now.wrapping_sub(deadline).unsigned_abs();
                    if now < deadline && wrapped_distance <= 0x0293_2E00 {
                        return Some(Ok(InnerOutcome::Waiting));
                    }
                }
                let mouse_skip = count == 0 || top_int(args, count, 0).unwrap_or(0) != 0;
                let done = !host.movie_is_playing()
                    || (mouse_skip && host.movie_wait_event_flags(context_id) != 0)
                    || host.movie_wait_cancel_pressed();
                if done {
                    host.clear_movie_wait_input(context_id);
                    frame.wait_deadline = WaitDeadline::None;
                    self.stack.push(Value::int(0));
                    Some(Ok(InnerOutcome::Normal))
                } else {
                    frame.wait_deadline = WaitDeadline::At(now.wrapping_add(10));
                    Some(Ok(InnerOutcome::Waiting))
                }
            }
            0x2075C300 => {
                let mask = if self.input_suppressed && !host.input_suppression_bypassed()
                {
                    0
                } else {
                    host.key_modifier_mask()
                };
                eprintln!("[INPUT] get_key_state → mask=0x{:X}", mask);
                self.stack.push(Value::int(mask as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x892E9B20 => {
                let mask = if self.input_suppressed && !host.input_suppression_bypassed()
                {
                    0
                } else {
                    host.recent_key_event_mask(self.active_function_id) & 0x3f
                };
                self.stack.push(Value::int(mask as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x929A367D => {
                let on = (!self.input_suppressed || host.input_suppression_bypassed())
                    && host.key_capslock_on();
                eprintln!("[INPUT] get_key_state_flags (CapsLock) → {}", on);
                self.stack.push(Value::int(on as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3C84073C => {
                let held = host.key_shift_pressed();
                eprintln!("[INPUT] win_GetKeyState(VK_SHIFT) → held={}", held);
                let mask = if held {
                    0
                } else {
                    i32::from(self.native_mode_bits & 0b111)
                };
                self.stack.push(Value::int(mask));
                Some(Ok(InnerOutcome::Normal))
            }
            0xEFD49BC9 => {
                let x = host.mouse_x();
                eprintln!("[INPUT] get_mouse_x → {}", x);
                self.stack.push(Value::int(x));
                Some(Ok(InnerOutcome::Normal))
            }
            0x72DB7ABF => {
                let y = host.mouse_y();
                eprintln!("[INPUT] get_mouse_y → {}", y);
                self.stack.push(Value::int(y));
                Some(Ok(InnerOutcome::Normal))
            }
            0x171AEE22 => {
                let x = top_int(args, count, 0).unwrap_or(0);
                let y = top_int(args, count, 1).unwrap_or(0);
                host.set_viewport_offset(x, y);
                eprintln!("[INPUT] set_viewport_offset ({},{})", x, y);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD4590BD3 => {
                let x = top_int(args, count, 0).unwrap_or(0);
                let y = top_int(args, count, 1).unwrap_or(0);
                host.warp_cursor(x, y);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3670B283 => {
                let inside = host.cursor_inside();
                eprintln!("[INPUT] get_cursor_screen_pos → inside={inside}");
                self.stack.push(Value::int(inside as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0xF8D18340 => {
                let id = top_int(args, count, 0).unwrap_or(0);
                let x = top_int(args, count, 1).unwrap_or(0);
                let y = top_int(args, count, 2).unwrap_or(0);
                let w = top_int(args, count, 3).unwrap_or(0);
                let h = top_int(args, count, 4).unwrap_or(0);
                host.add_hotspot(
                    self.active_function_id,
                    self.frames.len(),
                    Hotspot {
                        id,
                        x,
                        y,
                        width: w,
                        height: h,
                        on_enter: top_int(args, count, 5).unwrap_or(0) as u32,
                        on_leave: top_int(args, count, 6).unwrap_or(0) as u32,
                        on_click: top_int(args, count, 7).unwrap_or(0) as u32,
                        group: top_int(args, count, 8).unwrap_or(0),
                    },
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xA7C6E918 => {
                host.set_frame_input_callbacks(
                    self.active_function_id,
                    self.frames.len(),
                    FrameInputCallbacks {
                        event_a: top_int(args, count, 0).unwrap_or(0) as u32,
                        event_b: top_int(args, count, 1).unwrap_or(0) as u32,
                        event_c: top_int(args, count, 2).unwrap_or(0) as u32,
                        key_event: top_int(args, count, 3).unwrap_or(0) as u32,
                    },
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD538F7B5 => {
                let x = top_int(args, count, 0).unwrap_or(0);
                let y = top_int(args, count, 1).unwrap_or(0);
                host.set_hotspot_origin(self.active_function_id, x, y);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3A3BFB29 => {
                let active = !self.input_suppressed || host.input_suppression_bypassed();
                if active {
                    if let Some(event) = host
                        .hotspot_process(self.active_function_id, self.frames.len())
                    {
                        self.pending_hotspot_callback = Some(event);
                    }
                }
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xA909A32A => {
                let a0 = top_int(args, count, 0).unwrap_or(0);
                let a1 = top_int(args, count, 1).unwrap_or(0);
                let a2 = top_int(args, count, 2).unwrap_or(0);
                host.mouse_capture_init([
                    a0 as u32,
                    a1 as u32,
                    a2 as u32,
                ]);
                host.drag_init(a0, a1, a2);
                eprintln!("[DRAG] init ({},{},{})", a0, a1, a2);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xAF6571AB => {
                host.mouse_capture_end();
                host.drag_end();
                eprintln!("[DRAG] end");
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x163C0878 | 0xD215E29A => {
                let button = if hash == 0x163C0878 { 0 } else { 1 };
                let mut callbacks = [0u32; 7];
                for (index, slot) in callbacks.iter_mut().enumerate() {
                    *slot = top_int(args, count, index).unwrap_or(0) as u32;
                }
                host.set_mouse_capture_callbacks(button, callbacks);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x50846AD3 => {
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xAD0F8767 => {
                if let Some(event) = host.mouse_capture_poll() {
                    self.pending_hotspot_callback = Some(HotspotEvent {
                        callback_hash: event.callback_hash,
                        args: event.args,
                    });
                }
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD34E9B28 => {
                let key = top_int(args, count, 0).unwrap_or(0);
                let pressed = if self.input_suppressed && !host.input_suppression_bypassed()
                {
                    let _ = host.kb_read(key);
                    false
                } else {
                    host.kb_read(key)
                };
                self.stack.push(Value::int(i32::from(pressed)));
                Some(Ok(InnerOutcome::Normal))
            }
            0x05B1A6E8 => {
                host.set_keyboard_disabled(false);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD5999D46 => {
                let previous_disabled = host.set_keyboard_disabled(true);
                self.stack.push(Value::int(i32::from(!previous_disabled)));
                Some(Ok(InnerOutcome::Normal))
            }
            0xA79731A2 => {
                let name = top_str(args, count, 0);
                let clear = top_int(args, count, 1).unwrap_or(1) != 0;
                let x = top_int(args, count, 2).unwrap_or(0);
                let y = top_int(args, count, 3).unwrap_or(0);
                let w = top_int(args, count, 4).unwrap_or(0);
                let h = top_int(args, count, 5).unwrap_or(0);
                let skip = has_retval && self.native_effect_skip_active(host);
                if !skip {
                    host.movie_play_with(
                        name,
                        true,
                        x,
                        y,
                        w,
                        h,
                        MoviePlayback::default(),
                    );
                }
                eprintln!(
                    "[VIDEO] play {:?} clear={} rect=({},{},{},{}) skip={}",
                    String::from_utf8_lossy(name), clear, x, y, w, h, skip
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD14A4D9C => {
                let name = top_str(args, count, 0);
                let clear = top_int(args, count, 1).unwrap_or(1) != 0;
                let x = top_int(args, count, 2).unwrap_or(0);
                let y = top_int(args, count, 3).unwrap_or(0);
                let w = top_int(args, count, 4).unwrap_or(0);
                let h = top_int(args, count, 5).unwrap_or(0);
                let skip = has_retval && self.native_effect_skip_active(host);
                if !skip {
                    host.movie_play_with(
                        name,
                        true,
                        x,
                        y,
                        w,
                        h,
                        MoviePlayback { repeat: true, ..MoviePlayback::default() },
                    );
                }
                eprintln!(
                    "[VIDEO] play_repeat {:?} clear={} rect=({},{},{},{}) skip={}",
                    String::from_utf8_lossy(name), clear, x, y, w, h, skip
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x18423EAA => {
                let name = top_str(args, count, 0);
                let from = top_int(args, count, 1).unwrap_or(0);
                let to = top_int(args, count, 2).unwrap_or(-1);
                let clear = top_int(args, count, 3).unwrap_or(1) != 0;
                let x = top_int(args, count, 4).unwrap_or(0);
                let y = top_int(args, count, 5).unwrap_or(0);
                let w = top_int(args, count, 6).unwrap_or(0);
                let h = top_int(args, count, 7).unwrap_or(0);
                host.movie_play_with(
                    name,
                    true,
                    x,
                    y,
                    w,
                    h,
                    MoviePlayback { repeat: false, range_from_ms: from, range_to_ms: to },
                );
                eprintln!(
                    "[VIDEO] play_fromto {:?} from={} to={} clear={} rect=({},{},{},{})",
                    String::from_utf8_lossy(name), from, to, clear, x, y, w, h
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x6F5689E4 => {
                let name = top_str(args, count, 0);
                let loop_ = if count >= 2 {
                    top_int(args, count, 1).unwrap_or(0) != 0
                } else {
                    true
                };
                let start_pos = top_int(args, count, 2).unwrap_or(0);
                let range_to = top_int(args, count, 3).unwrap_or(-1);
                let skip = has_retval && self.native_effect_skip_active(host);
                if !skip {
                    host.movie_texture_play(name, loop_, start_pos, range_to);
                }
                eprintln!(
                    "[VIDEO] texture_play {:?} repeat={} from={} to={} skip={}",
                    String::from_utf8_lossy(name), loop_, start_pos, range_to, skip
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x78A31C03 => {
                let page = host.movie_frame_update();
                eprintln!("[VIDEO] texture → page={}", page);
                self.stack.push(Value::int(page as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0xEADD9484 => {
                host.movie_texture_stop();
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x80F94706 => {
                let volume = top_int(args, count, 0).unwrap_or(1000);
                host.movie_texture_set_volume(volume);
                eprintln!("[VIDEO] texture_volume={}", volume);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            _ => None,
        }
    }
}
fn from_top(args: &[Value], count: usize, n: usize) -> Option<&Value> {
    let real = count.min(args.len());
    if n >= real {
        return None;
    }
    args.get(real - 1 - n)
}
fn top_int(args: &[Value], count: usize, n: usize) -> Option<i32> {
    from_top(args, count, n).and_then(|v| v.as_int())
}
fn top_str(args: &[Value], count: usize, n: usize) -> &[u8] {
    from_top(args, count, n).and_then(|v| v.as_str_bytes()).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::Vm;
    use std::collections::HashMap;
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct PlayRecord {
        name: Vec<u8>,
        visible: bool,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        playback: MoviePlayback,
    }
    struct MockHost {
        kb: HashMap<i32, bool>,
        kb_reads: Vec<i32>,
        disabled: bool,
        disable_calls: Vec<bool>,
        capture_inits: Vec<[u32; 3]>,
        capture_ends: usize,
        capture_callbacks: Vec<(i32, [u32; 7])>,
        poll_event: Option<HotspotEvent>,
        poll_calls: usize,
        now: i32,
        plays: Vec<PlayRecord>,
        texture_plays: Vec<(Vec<u8>, bool, i32, i32)>,
        texture_volume: Vec<i32>,
        texture_stops: usize,
        movie_page: u32,
        movie_playing: bool,
        movie_wait_flags: u8,
        movie_cancel: bool,
        movie_wait_clears: usize,
        click_clears: usize,
        four_key_active: bool,
        recent_mask: u32,
        hotspot_calls: usize,
    }
    impl Default for MockHost {
        fn default() -> Self {
            Self {
                kb: HashMap::new(),
                kb_reads: Vec::new(),
                disabled: false,
                disable_calls: Vec::new(),
                capture_inits: Vec::new(),
                capture_ends: 0,
                capture_callbacks: Vec::new(),
                poll_event: None,
                poll_calls: 0,
                now: 0,
                plays: Vec::new(),
                texture_plays: Vec::new(),
                texture_volume: Vec::new(),
                texture_stops: 0,
                movie_page: 0,
                movie_playing: false,
                movie_wait_flags: 0,
                movie_cancel: false,
                movie_wait_clears: 0,
                click_clears: 0,
                four_key_active: false,
                recent_mask: 0,
                hotspot_calls: 0,
            }
        }
    }
    impl Host for MockHost {
        fn kb_read(&mut self, key: i32) -> bool {
            self.kb_reads.push(key);
            self.kb.remove(&key).unwrap_or(false)
        }
        fn set_keyboard_disabled(&mut self, disabled: bool) -> bool {
            self.disable_calls.push(disabled);
            let previous = self.disabled;
            self.disabled = disabled;
            previous
        }
        fn mouse_capture_init(&mut self, callbacks: [u32; 3]) {
            self.capture_inits.push(callbacks);
        }
        fn mouse_capture_end(&mut self) {
            self.capture_ends += 1;
        }
        fn set_mouse_capture_callbacks(&mut self, button: i32, callbacks: [u32; 7]) {
            self.capture_callbacks.push((button, callbacks));
        }
        fn mouse_capture_poll(&mut self) -> Option<HotspotEvent> {
            self.poll_calls += 1;
            self.poll_event.take()
        }
        fn get_timestamp(&mut self) -> i32 {
            self.now
        }
        fn movie_play_with(
            &mut self,
            name: &[u8],
            visible: bool,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            playback: MoviePlayback,
        ) {
            self.plays.push(PlayRecord {
                name: name.to_vec(),
                visible,
                x,
                y,
                w,
                h,
                playback,
            });
        }
        fn movie_texture_play(
            &mut self,
            name: &[u8],
            loop_: bool,
            range_from_ms: i32,
            range_to_ms: i32,
        ) {
            self.texture_plays.push((
                name.to_vec(),
                loop_,
                range_from_ms,
                range_to_ms,
            ));
        }
        fn movie_frame_update(&mut self) -> u32 {
            self.movie_page
        }
        fn movie_texture_stop(&mut self) {
            self.texture_stops += 1;
        }
        fn movie_texture_set_volume(&mut self, value: i32) {
            self.texture_volume.push(value);
        }
        fn movie_is_playing(&mut self) -> bool {
            self.movie_playing
        }
        fn movie_wait_event_flags(&mut self, _context_id: u32) -> u8 {
            self.movie_wait_flags
        }
        fn movie_wait_cancel_pressed(&mut self) -> bool {
            self.movie_cancel
        }
        fn clear_movie_wait_input(&mut self, _context_id: u32) {
            self.movie_wait_clears += 1;
        }
        fn clear_mouse_click_buffer(&mut self) {
            self.click_clears += 1;
        }
        fn four_key_wait_active(&mut self) -> bool {
            self.four_key_active
        }
        fn recent_key_event_mask(&mut self, _context_id: u32) -> u32 {
            self.recent_mask
        }
        fn hotspot_process(
            &mut self,
            _context_id: u32,
            _frame_depth: usize,
        ) -> Option<HotspotEvent> {
            self.hotspot_calls += 1;
            None
        }
    }
    fn encode_arg(code: &mut Vec<u8>, value: &Value) {
        if let Some(int) = value.as_int() {
            code.extend_from_slice(&0x800u16.to_le_bytes());
            code.extend_from_slice(&int.to_le_bytes());
        } else {
            let bytes = value.as_str_bytes().expect("string test argument");
            code.extend_from_slice(&0x801u16.to_le_bytes());
            code.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
            code.extend_from_slice(bytes);
        }
    }
    fn call<H: Host>(vm: &mut Vm, host: &mut H, hash: u32, args: &[Value]) -> Value {
        let mut code = Vec::new();
        for value in args.iter().rev() {
            encode_arg(&mut code, value);
        }
        code.extend_from_slice(&0x834u16.to_le_bytes());
        code.extend_from_slice(&hash.to_le_bytes());
        code.extend_from_slice(&(args.len() as i16).to_le_bytes());
        let script = vm.load_script(code);
        vm.push_frame(script, 0, "input-test").unwrap();
        for _ in 0..=args.len() {
            vm.step(host).unwrap();
        }
        vm.stack.peek().cloned().expect("result on stack")
    }
    #[test]
    fn kb_read_and_keyboard_gate_route_to_host() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.kb.insert(13, true);
        assert_eq!(
            call(&mut vm, &mut host, 0xD34E9B28, &[Value::int(13)]).as_int(),
            Some(1)
        );
        assert_eq!(
            call(&mut vm, &mut host, 0xD34E9B28, &[Value::int(13)]).as_int(),
            Some(0)
        );
        assert_eq!(host.kb_reads, vec![13, 13]);
        assert_eq!(call(&mut vm, &mut host, 0xD5999D46, &[]).as_int(), Some(1));
        assert_eq!(call(&mut vm, &mut host, 0xD5999D46, &[]).as_int(), Some(0));
        assert_eq!(call(&mut vm, &mut host, 0x05B1A6E8, &[]).as_int(), Some(0));
        assert_eq!(host.disable_calls, vec![true, true, false]);
        assert!(!host.disabled);
    }
    #[test]
    fn mouse_capture_syscalls_route_to_host() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        let value = call(
            &mut vm,
            &mut host,
            0xA909A32A,
            &[Value::int(1), Value::int(2), Value::int(3)],
        );
        assert_eq!(value.as_int(), Some(0));
        assert_eq!(host.capture_inits, vec![[1, 2, 3]]);
        let value = call(&mut vm, &mut host, 0xAF6571AB, &[]);
        assert_eq!(value.as_int(), Some(0));
        assert_eq!(host.capture_ends, 1);
        let args: Vec<Value> = (1..=7).map(Value::int).collect();
        let value = call(&mut vm, &mut host, 0xD215E29A, &args);
        assert_eq!(value.as_int(), Some(0));
        let value = call(&mut vm, &mut host, 0x163C0878, &args);
        assert_eq!(value.as_int(), Some(0));
        assert_eq!(
            host.capture_callbacks,
            vec![
                (1, [1, 2, 3, 4, 5, 6, 7]),
                (0, [1, 2, 3, 4, 5, 6, 7]),
            ]
        );
        host.poll_event = Some(HotspotEvent {
            callback_hash: 0x1234,
            args: vec![4, 5],
        });
        let value = call(&mut vm, &mut host, 0xAD0F8767, &[]);
        assert_eq!(value.as_int(), Some(0));
        assert_eq!(host.poll_calls, 1);
        assert_eq!(call(&mut vm, &mut host, 0x50846AD3, &[]).as_int(), Some(0));
    }

    fn push_call(vm: &mut Vm, hash: u32, args: &[Value]) {
        let mut code = Vec::new();
        for value in args.iter().rev() {
            encode_arg(&mut code, value);
        }
        code.extend_from_slice(&0x834u16.to_le_bytes());
        code.extend_from_slice(&hash.to_le_bytes());
        code.extend_from_slice(&(args.len() as i16).to_le_bytes());
        let script = vm.load_script(code);
        vm.push_frame(script, 0, "input-test").unwrap();
    }
    fn step_to_syscall<H: Host>(
        vm: &mut Vm,
        host: &mut H,
        args_len: usize,
    ) -> crate::exec::StepResult {
        let mut result = crate::exec::StepResult::Continue;
        for _ in 0..=args_len {
            result = vm.step(host).unwrap();
            if result != crate::exec::StepResult::Continue {
                break;
            }
        }
        result
    }
    #[test]
    fn movie_play_variants_parse_arguments() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        call(&mut vm, &mut host, 0xA79731A2, &[Value::string(b"a.avi".to_vec())]);
        call(
            &mut vm,
            &mut host,
            0xA79731A2,
            &[
                Value::string(b"b.avi".to_vec()),
                Value::int(0),
                Value::int(10),
                Value::int(20),
                Value::int(320),
                Value::int(240),
            ],
        );
        call(
            &mut vm,
            &mut host,
            0xD14A4D9C,
            &[
                Value::string(b"c.avi".to_vec()),
                Value::int(1),
                Value::int(5),
                Value::int(6),
                Value::int(640),
                Value::int(480),
            ],
        );
        call(
            &mut vm,
            &mut host,
            0x18423EAA,
            &[
                Value::string(b"d.avi".to_vec()),
                Value::int(1000),
                Value::int(4000),
                Value::int(0),
                Value::int(1),
                Value::int(2),
                Value::int(3),
                Value::int(4),
            ],
        );
        assert_eq!(
            host.plays,
            vec![
                PlayRecord {
                    name: b"a.avi".to_vec(),
                    visible: true,
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                    playback: MoviePlayback::default(),
                },
                PlayRecord {
                    name: b"b.avi".to_vec(),
                    visible: true,
                    x: 10,
                    y: 20,
                    w: 320,
                    h: 240,
                    playback: MoviePlayback::default(),
                },
                PlayRecord {
                    name: b"c.avi".to_vec(),
                    visible: true,
                    x: 5,
                    y: 6,
                    w: 640,
                    h: 480,
                    playback: MoviePlayback {
                        repeat: true,
                        range_from_ms: 0,
                        range_to_ms: -1,
                    },
                },
                PlayRecord {
                    name: b"d.avi".to_vec(),
                    visible: true,
                    x: 1,
                    y: 2,
                    w: 3,
                    h: 4,
                    playback: MoviePlayback {
                        repeat: false,
                        range_from_ms: 1000,
                        range_to_ms: 4000,
                    },
                },
            ]
        );
    }
    #[test]
    fn movie_texture_syscalls_route_to_host() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        call(&mut vm, &mut host, 0x6F5689E4, &[Value::string(b"t.avi".to_vec())]);
        call(
            &mut vm,
            &mut host,
            0x6F5689E4,
            &[
                Value::string(b"u.avi".to_vec()),
                Value::int(0),
                Value::int(250),
                Value::int(900),
            ],
        );
        call(&mut vm, &mut host, 0x80F94706, &[Value::int(400)]);
        host.movie_page = 77;
        assert_eq!(
            call(&mut vm, &mut host, 0x78A31C03, &[]).as_int(),
            Some(77)
        );
        assert_eq!(call(&mut vm, &mut host, 0xEADD9484, &[]).as_int(), Some(0));
        assert_eq!(
            host.texture_plays,
            vec![
                (b"t.avi".to_vec(), true, 0, -1),
                (b"u.avi".to_vec(), false, 250, 900),
            ]
        );
        assert_eq!(host.texture_volume, vec![400]);
        assert_eq!(host.texture_stops, 1);
    }
    #[test]
    fn movie_wait_cancel_gating_and_clearing() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.movie_playing = true;
        host.movie_wait_flags = 1;
        push_call(&mut vm, 0xF63CB36C, &[Value::int(0)]);
        assert_eq!(
            step_to_syscall(&mut vm, &mut host, 1),
            crate::exec::StepResult::Waiting
        );
        host.now = 100;
        host.movie_cancel = true;
        assert_eq!(
            vm.step(&mut host).unwrap(),
            crate::exec::StepResult::Continue
        );
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
        assert_eq!(host.movie_wait_clears, 1);

        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.movie_playing = true;
        host.movie_wait_flags = 1;
        push_call(&mut vm, 0xF63CB36C, &[]);
        assert_eq!(
            step_to_syscall(&mut vm, &mut host, 0),
            crate::exec::StepResult::Continue
        );
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
        assert_eq!(host.movie_wait_clears, 1);

        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.movie_playing = false;
        push_call(&mut vm, 0xF63CB36C, &[Value::int(1)]);
        assert_eq!(
            step_to_syscall(&mut vm, &mut host, 1),
            crate::exec::StepResult::Continue
        );
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
    }
    #[test]
    fn mk_unwait_waits_for_release_then_clears_clicks() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.four_key_active = true;
        push_call(&mut vm, 0x1204D7E8, &[]);
        assert_eq!(
            step_to_syscall(&mut vm, &mut host, 0),
            crate::exec::StepResult::Waiting
        );
        host.four_key_active = false;
        host.now = 100;
        assert_eq!(
            vm.step(&mut host).unwrap(),
            crate::exec::StepResult::Continue
        );
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
        assert_eq!(host.click_clears, 1);

        let mut vm = Vm::new();
        let mut host = MockHost::default();
        push_call(&mut vm, 0x1204D7E8, &[]);
        assert_eq!(
            step_to_syscall(&mut vm, &mut host, 0),
            crate::exec::StepResult::Continue
        );
        assert_eq!(host.click_clears, 1);
    }

    #[test]
    fn mk_wait_and_mk_read_return_and_wait_for_mask() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.recent_mask = 0b101001;
        assert_eq!(
            call(&mut vm, &mut host, 0x892E9B20, &[]).as_int(),
            Some(0b101001)
        );
        host.recent_mask = 0;
        push_call(&mut vm, 0x008ACBC0, &[]);
        assert_eq!(
            step_to_syscall(&mut vm, &mut host, 0),
            crate::exec::StepResult::Waiting
        );
        host.recent_mask = 0b000100;
        host.now = 100;
        assert_eq!(
            vm.step(&mut host).unwrap(),
            crate::exec::StepResult::Continue
        );
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0b000100));
    }

    #[test]
    fn mouse_disable_suppresses_kb_read_and_areaevent_callbacks() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.kb.insert(13, true);
        vm.input_suppressed = true;
        assert_eq!(call(&mut vm, &mut host, 0xD34E9B28, &[Value::int(13)]).as_int(), Some(0));
        assert_eq!(host.kb_reads, vec![13]);
        assert_eq!(call(&mut vm, &mut host, 0x3A3BFB29, &[]).as_int(), Some(0));
        assert_eq!(host.hotspot_calls, 0);
        vm.input_suppressed = false;
        assert_eq!(call(&mut vm, &mut host, 0x3A3BFB29, &[]).as_int(), Some(0));
        assert_eq!(host.hotspot_calls, 1);
    }
}
