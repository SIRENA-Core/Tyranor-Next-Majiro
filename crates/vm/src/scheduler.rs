use crate::exec::{CallFrame, CtxState, StepResult, Vm, VmError, WaitDeadline};
use crate::host::Host;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedSignal {
    Waiting,
    WaitingNoPresent,
    LoadRequested,
    QuitRequested,
    BudgetExhausted,
    TimeSliced,
    RootExited,
    Terminated,
}
fn select_button_target(
    frame: &CallFrame,
    mask: u8,
    fast_forward: bool,
) -> Option<(usize, Option<usize>)> {
    let candidates = [
        (
            fast_forward || mask & 0b001 != 0,
            frame.jump_target_a,
            frame.jump_target_a_sp,
        ),
        (mask & 0b010 != 0, frame.jump_target_b, frame.jump_target_b_sp),
        (mask & 0b100 != 0, frame.jump_target_c, frame.jump_target_c_sp),
    ];
    candidates.into_iter().find_map(|(active, target, stack_size)| {
        active.then_some(target).flatten().map(|target| (target, stack_size))
    })
}
fn apply_signal_to_context(
    frames: &mut Vec<CallFrame>,
    stack: &mut crate::value::Stack,
    mask: u8,
    fast_forward: bool,
) -> bool {
    for depth in (0..frames.len()).rev() {
        let Some((target, stack_size)) = select_button_target(&frames[depth], mask, fast_forward)
        else {
            continue;
        };
        let stack_size = stack_size.unwrap_or(frames[depth].stack_base);
        frames.truncate(depth + 1);
        stack.truncate(stack_size);
        let frame = &mut frames[depth];
        frame.cursor.ip = target;
        frame.jump_target_a = None;
        frame.jump_target_b = None;
        frame.jump_target_c = None;
        frame.jump_target_a_sp = None;
        frame.jump_target_b_sp = None;
        frame.jump_target_c_sp = None;
        frame.wait_deadline = WaitDeadline::None;
        frame.wait_fast_interrupt = false;
        return true;
    }
    false
}
impl Vm {
    pub fn set_schedule_wall_slice(&mut self, slice: Option<std::time::Duration>) {
        self.schedule_wall_slice = slice;
    }
    pub fn schedule<H: Host>(
        &mut self,
        host: &mut H,
        budget: usize,
    ) -> Result<SchedSignal, VmError> {
        if self.pending_load.is_some() {
            return Ok(SchedSignal::LoadRequested);
        }
        if self.quit_requested {
            return Ok(SchedSignal::QuitRequested);
        }
        if !self.scheduler_no_present {
            host.begin_scheduler_tick();
        }
        self.wake_waiting_contexts(host.get_timestamp());
        self.process_pending_context_phases();
        self.propagate_parent_transitions();
        let snapshot_len = self.suspended_ctxs.len();
        let mut snapshot_cursor = snapshot_len;
        let mut active_slice = None;
        let slice = self.schedule_wall_slice;
        let pass_started = slice.map(|_| web_time::Instant::now());
        for step in 0..budget {
            if step & 0x3FF == 0x3FF {
                if let (Some(deadline), Some(start)) = (slice, pass_started) {
                    if start.elapsed() >= deadline {
                        return Ok(SchedSignal::TimeSliced);
                    }
                }
            }
            if active_slice.is_some_and(|idx| !self.is_ctx_runnable(idx)) {
                active_slice = None;
            }
            if active_slice.is_none() {
                while snapshot_cursor > 0 {
                    snapshot_cursor -= 1;
                    let candidate = snapshot_cursor;
                    if candidate != self.current_ctx
                        && self.suspended_ctxs[candidate].is_none()
                    {
                        continue;
                    }
                    if self.is_ctx_runnable(candidate) {
                        active_slice = Some(candidate);
                        break;
                    }
                }
            }
            let Some(ctx_idx) = active_slice else {
                return Ok(self.scheduler_turn_complete_signal());
            };
            if ctx_idx != self.current_ctx {
                self.switch_ctx(ctx_idx);
            }
            if self.active_state == CtxState::Idle {
                self.active_state = CtxState::Running;
            }
            match self.step(host)? {
                StepResult::Continue => {}
                StepResult::Waiting => {
                    self.active_state = CtxState::Waiting;
                    active_slice = None;
                }
                StepResult::YieldNoPresent => {
                    self.active_state = CtxState::Waiting;
                    active_slice = None;
                }
                StepResult::Returned => {
                    if self.frames.is_empty() {
                        if self.is_root_ctx() && self.active_state != CtxState::Inactive
                        {
                            return Ok(SchedSignal::RootExited);
                        } else if self.active_state != CtxState::Inactive {
                            self.mark_ctx_finished();
                            active_slice = None;
                        }
                    }
                }
                StepResult::Exited => {
                    if self.is_root_ctx() && self.active_state != CtxState::Inactive {
                        return Ok(SchedSignal::RootExited);
                    } else if self.active_state != CtxState::Inactive {
                        self.mark_ctx_finished();
                        active_slice = None;
                    }
                }
            }
            if self.pending_load.is_some() {
                return Ok(SchedSignal::LoadRequested);
            }
            if self.quit_requested {
                return Ok(SchedSignal::QuitRequested);
            }
        }
        Ok(SchedSignal::BudgetExhausted)
    }
    fn is_ctx_runnable(&self, idx: usize) -> bool {
        if idx == self.current_ctx {
            !self.frames.is_empty()
                && matches!(self.active_state, CtxState::Idle | CtxState::Running)
        } else {
            self.suspended_ctxs
                .get(idx)
                .and_then(|c| c.as_ref())
                .map(|c| {
                    !c.frames.is_empty()
                        && matches!(c.state, CtxState::Idle | CtxState::Running)
                })
                .unwrap_or(false)
        }
    }
    fn wake_waiting_contexts(&mut self, now_ms: i32) {
        fn deadline_is_still_pending(deadline: i32, now_ms: i32) -> bool {
            now_ms < deadline
                && now_ms.wrapping_sub(deadline).wrapping_abs() <= 0x0293_2E00
        }
        fn should_wake(frames: &[CallFrame], now_ms: i32) -> bool {
            match frames.last().map(|frame| frame.wait_deadline) {
                Some(WaitDeadline::At(deadline)) => {
                    !deadline_is_still_pending(deadline, now_ms)
                }
                Some(WaitDeadline::Never) => false,
                Some(WaitDeadline::None) | None => true,
            }
        }
        self.interrupt_fast_forward_wait(now_ms);
        if self.active_state == CtxState::Waiting && should_wake(&self.frames, now_ms) {
            self.active_state = CtxState::Running;
            if let Some(frame) = self.frames.last_mut() {
                frame.wait_fast_interrupt = false;
            }
        }
        for ctx in self.suspended_ctxs.iter_mut().flatten() {
            if ctx.state == CtxState::Waiting && should_wake(&ctx.frames, now_ms) {
                ctx.state = CtxState::Running;
                if let Some(frame) = ctx.frames.last_mut() {
                    frame.wait_fast_interrupt = false;
                }
            }
        }
    }
    fn interrupt_fast_forward_wait(&mut self, now_ms: i32) {
        fn interrupt(frames: &mut [CallFrame], now_ms: i32) {
            let Some(frame) = frames.last_mut() else {
                return;
            };
            if !frame.wait_fast_interrupt {
                return;
            }
            match frame.wait_deadline {
                WaitDeadline::At(deadline) if now_ms < deadline => {
                    frame.wait_deadline = WaitDeadline::At(now_ms.wrapping_sub(1));
                }
                WaitDeadline::Never => {
                    frame.wait_deadline = WaitDeadline::At(now_ms.wrapping_sub(1));
                }
                _ => {}
            }
            frame.wait_fast_interrupt = false;
        }
        if !self.native_fast_forward_active() {
            return;
        }
        if self.current_ctx == 0 {
            if self.active_state == CtxState::Waiting {
                interrupt(&mut self.frames, now_ms);
            }
        } else if let Some(Some(ctx)) = self.suspended_ctxs.get_mut(0) {
            if ctx.state == CtxState::Waiting {
                interrupt(&mut ctx.frames, now_ms);
            }
        }
    }
    fn has_waiting_contexts(&self) -> bool {
        self.active_state == CtxState::Waiting
            || self
                .suspended_ctxs
                .iter()
                .flatten()
                .any(|ctx| ctx.state == CtxState::Waiting)
    }
    fn has_runnable_contexts(&self) -> bool {
        (0..self.suspended_ctxs.len()).any(|idx| self.is_ctx_runnable(idx))
    }
    fn scheduler_turn_complete_signal(&self) -> SchedSignal {
        if self.has_waiting_contexts() || self.has_runnable_contexts() {
            if self.scheduler_no_present {
                SchedSignal::WaitingNoPresent
            } else {
                SchedSignal::Waiting
            }
        } else {
            SchedSignal::Terminated
        }
    }
    pub fn consume_scheduler_input_boundary<H: Host>(&mut self, host: &mut H) -> bool {
        let fast_forward = self.native_fast_forward_active();
        self.apply_scheduler_button_targets(host, fast_forward)
    }
    fn apply_scheduler_button_targets<H: Host>(
        &mut self,
        host: &mut H,
        fast_forward: bool,
    ) -> bool {
        let active_mask = host.scheduler_button_latches(self.active_function_id) & 0b111;
        let active_jumped = if active_mask != 0 || fast_forward {
            apply_signal_to_context(&mut self.frames, &mut self.stack, active_mask, fast_forward)
        } else {
            false
        };
        if active_mask != 0 || active_jumped {
            crate::text_trace!(
                "[VM] SCHED_INPUT ctx=0x{:08X} mask=0b{active_mask:03b} fast_forward={fast_forward} jumped_top={active_jumped}",
                self.active_function_id
            );
        }
        if active_jumped {
            host.consume_scheduler_button_latches(self.active_function_id, 0b111);
            crate::text_trace!(
                "[VM] SCHED_INPUT_CONSUME ctx=0x{:08X} mask=0b111", self
                .active_function_id
            );
        }
        let mut jumped = active_jumped;
        if jumped && self.active_state == CtxState::Waiting {
            self.active_state = CtxState::Running;
        }
        for ctx in self.suspended_ctxs.iter_mut().flatten() {
            let mask = host.scheduler_button_latches(ctx.function_id) & 0b111;
            let ctx_jumped = if mask != 0 || fast_forward {
                apply_signal_to_context(&mut ctx.frames, &mut ctx.stack, mask, fast_forward)
            } else {
                false
            };
            if mask != 0 || ctx_jumped {
                crate::text_trace!(
                    "[VM] SCHED_INPUT ctx=0x{:08X} mask=0b{mask:03b} fast_forward={fast_forward} jumped_top={ctx_jumped}",
                    ctx.function_id
                );
            }
            if ctx_jumped {
                host.consume_scheduler_button_latches(ctx.function_id, 0b111);
                crate::text_trace!(
                    "[VM] SCHED_INPUT_CONSUME ctx=0x{:08X} mask=0b111", ctx.function_id
                );
            }
            if ctx_jumped && ctx.state == CtxState::Waiting {
                ctx.state = CtxState::Running;
            }
            jumped |= ctx_jumped;
        }
        jumped
    }
    fn mark_ctx_finished(&mut self) {
        if self.current_ctx != 0 {
            self.active_state = CtxState::Inactive;
            self.frames.clear();
        }
    }
    pub fn start_scene(
        &mut self,
        script_idx: usize,
        entry_offset: usize,
        label: impl Into<String>,
    ) -> Result<(), VmError> {
        if self.current_ctx != 0
            && self.suspended_ctxs.first().and_then(Option::as_ref).is_some()
        {
            self.switch_ctx(0);
        }
        if self.frames.is_empty() {
            self.active_state = CtxState::Running;
            self.active_phase = crate::exec::CtxPhase::Initial;
            self.active_finalizer_target = None;
            self.push_frame(script_idx, entry_offset, label)?;
        } else {
            let new_idx = self.create_ctx(self.suspended_ctxs.len() as u32);
            self.switch_ctx(new_idx);
            self.push_frame(script_idx, entry_offset, label)?;
        }
        Ok(())
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::{CtxState, Vm};
    use crate::host::Host;
    use crate::value::Value;

    struct TestHost {
        latches: std::collections::HashMap<u32, u8>,
        consumed: Vec<(u32, u8)>,
        now: i32,
        cooperative: bool,
    }
    impl TestHost {
        fn new() -> Self {
            Self {
                latches: Default::default(),
                consumed: Vec::new(),
                now: 0,
                cooperative: false,
            }
        }
    }
    impl Host for TestHost {
        fn scheduler_button_latches(&mut self, context_id: u32) -> u8 {
            *self.latches.get(&context_id).unwrap_or(&0)
        }
        fn consume_scheduler_button_latches(&mut self, context_id: u32, mask: u8) {
            self.consumed.push((context_id, mask));
            if let Some(latched) = self.latches.get_mut(&context_id) {
                *latched &= !mask;
            }
        }
        fn get_timestamp(&mut self) -> i32 {
            self.now
        }
        fn cooperative_timers(&self) -> bool {
            self.cooperative
        }
    }
    fn load_rets(vm: &mut Vm, count: usize) -> usize {
        let mut code = Vec::with_capacity(count * 2);
        for _ in 0..count {
            code.extend_from_slice(&[0x2B, 0x08]);
        }
        vm.load_script(code)
    }

    #[test]
    fn scheduler_bsel_scans_inner_to_outer_and_unwinds() {
        let mut vm = Vm::new();
        let script = load_rets(&mut vm, 10);
        vm.push_frame(script, 0, "outer").unwrap();
        {
            let frame = &mut vm.frames[0];
            frame.cursor.ip = 12;
            frame.jump_target_a = Some(2);
            frame.jump_target_a_sp = Some(1);
            frame.jump_target_c = Some(6);
            frame.jump_target_c_sp = Some(1);
            frame.wait_deadline = WaitDeadline::At(500);
            frame.wait_fast_interrupt = true;
        }
        vm.stack.push(Value::int(1));
        vm.push_frame(script, 4, "inner").unwrap();
        vm.stack.push(Value::int(2));
        vm.stack.push(Value::int(3));
        vm.push_frame(script, 6, "inner2").unwrap();
        vm.active_state = CtxState::Waiting;
        assert_eq!(vm.frames.len(), 3);
        assert_eq!(vm.stack.len(), 4);
        let mut host = TestHost::new();
        host.latches.insert(0, 0b001);
        assert!(vm.consume_scheduler_input_boundary(&mut host));
        assert_eq!(vm.frames.len(), 1);
        assert_eq!(vm.frames[0].cursor.ip, 2);
        assert_eq!(vm.stack.len(), 1);
        assert_eq!(vm.active_state, CtxState::Running);
        let frame = &vm.frames[0];
        assert!(frame.jump_target_a.is_none());
        assert!(frame.jump_target_b.is_none());
        assert!(frame.jump_target_c.is_none());
        assert!(frame.jump_target_a_sp.is_none());
        assert!(frame.jump_target_b_sp.is_none());
        assert!(frame.jump_target_c_sp.is_none());
        assert_eq!(frame.wait_deadline, WaitDeadline::None);
        assert!(!frame.wait_fast_interrupt);
        assert_eq!(host.consumed, vec![(0, 0b111)]);
    }

    #[test]
    fn scheduler_bsel_prefers_inner_frame_and_keeps_outer_slots() {
        let mut vm = Vm::new();
        let script = load_rets(&mut vm, 8);
        vm.push_frame(script, 0, "outer").unwrap();
        vm.frames[0].cursor.ip = 4;
        vm.frames[0].jump_target_a = Some(12);
        vm.frames[0].jump_target_a_sp = Some(1);
        vm.push_frame(script, 2, "inner").unwrap();
        vm.frames[1].jump_target_a = Some(8);
        vm.frames[1].jump_target_a_sp = Some(2);
        vm.stack.push(Value::int(9));
        let mut host = TestHost::new();
        host.latches.insert(0, 0b001);
        assert!(vm.consume_scheduler_input_boundary(&mut host));
        assert_eq!(vm.frames.len(), 2);
        assert_eq!(vm.frames[1].cursor.ip, 8);
        assert!(vm.frames[1].jump_target_a.is_none());
        assert_eq!(vm.frames[0].cursor.ip, 4);
        assert_eq!(vm.frames[0].jump_target_a, Some(12));
        assert!(vm.frames[0].jump_target_a_sp.is_some());
        assert_eq!(host.consumed, vec![(0, 0b111)]);
    }

    #[test]
    fn scheduler_bsel_button_slots_match_emulator_kinds() {
        for (mask, expected) in [(0b001u8, 2usize), (0b010, 6), (0b100, 10)] {
            let mut vm = Vm::new();
            let script = load_rets(&mut vm, 10);
            vm.push_frame(script, 0, "t").unwrap();
            {
                let frame = &mut vm.frames[0];
                frame.cursor.ip = 14;
                frame.jump_target_a = Some(2);
                frame.jump_target_a_sp = Some(1);
                frame.jump_target_b = Some(6);
                frame.jump_target_b_sp = Some(1);
                frame.jump_target_c = Some(10);
                frame.jump_target_c_sp = Some(1);
            }
            let mut host = TestHost::new();
            host.latches.insert(0, mask);
            assert!(vm.consume_scheduler_input_boundary(&mut host));
            assert_eq!(vm.frames[0].cursor.ip, expected, "mask={mask:03b}");
            assert!(vm.frames[0].jump_target_a.is_none());
            assert!(vm.frames[0].jump_target_b.is_none());
            assert!(vm.frames[0].jump_target_c.is_none());
        }
    }

    #[test]
    fn scheduler_fast_forward_forces_left_slot() {
        let mut vm = Vm::new();
        let script = load_rets(&mut vm, 10);
        vm.push_frame(script, 0, "t").unwrap();
        {
            let frame = &mut vm.frames[0];
            frame.cursor.ip = 14;
            frame.jump_target_a = Some(2);
            frame.jump_target_a_sp = Some(1);
            frame.jump_target_b = Some(6);
            frame.jump_target_b_sp = Some(1);
            frame.jump_target_c = Some(10);
            frame.jump_target_c_sp = Some(1);
        }
        vm.native_mode_bits = 0b001;
        let mut host = TestHost::new();
        assert!(vm.consume_scheduler_input_boundary(&mut host));
        assert_eq!(vm.frames[0].cursor.ip, 2);
        assert!(vm.frames[0].jump_target_a.is_none());
        assert!(vm.frames[0].jump_target_b.is_none());
        assert!(vm.frames[0].jump_target_c.is_none());
        assert_eq!(host.consumed, vec![(0, 0b111)]);
    }

    #[test]
    fn fast_forward_wakes_main_wait_but_not_background() {
        let mut vm = Vm::new();
        let script = load_rets(&mut vm, 2);
        vm.push_frame(script, 0, "main").unwrap();
        let (bg_id, bg_idx) = vm.create_ctx_auto(None);
        assert_eq!(bg_id, 1);
        vm.switch_ctx(bg_idx);
        vm.push_frame(script, 0, "bg").unwrap();
        {
            let frame = vm.frames.last_mut().unwrap();
            frame.wait_deadline = WaitDeadline::At(1000);
            frame.wait_fast_interrupt = true;
        }
        vm.active_state = CtxState::Waiting;
        vm.switch_ctx(0);
        {
            let frame = vm.frames.last_mut().unwrap();
            frame.wait_deadline = WaitDeadline::At(1000);
            frame.wait_fast_interrupt = true;
        }
        vm.active_state = CtxState::Waiting;
        vm.native_mode_bits = 0b001;
        vm.wake_waiting_contexts(100);
        assert_eq!(vm.active_state, CtxState::Running);
        {
            let main_top = vm.frames.last().unwrap();
            assert_eq!(main_top.wait_deadline, WaitDeadline::At(99));
            assert!(!main_top.wait_fast_interrupt);
        }
        {
            let bg_ctx = vm.suspended_ctxs[bg_idx].as_ref().unwrap();
            assert_eq!(bg_ctx.state, CtxState::Waiting);
            assert_eq!(
                bg_ctx.frames.last().unwrap().wait_deadline,
                WaitDeadline::At(1000)
            );
            assert!(bg_ctx.frames.last().unwrap().wait_fast_interrupt);
        }
        vm.active_state = CtxState::Waiting;
        {
            let frame = vm.frames.last_mut().unwrap();
            frame.wait_deadline = WaitDeadline::At(5000);
            frame.wait_fast_interrupt = true;
        }
        vm.switch_ctx(bg_idx);
        {
            let frame = vm.frames.last_mut().unwrap();
            frame.wait_deadline = WaitDeadline::At(5000);
            frame.wait_fast_interrupt = true;
        }
        vm.active_state = CtxState::Waiting;
        vm.wake_waiting_contexts(100);
        assert_eq!(vm.active_state, CtxState::Waiting);
        assert_eq!(
            vm.frames.last().unwrap().wait_deadline,
            WaitDeadline::At(5000)
        );
        assert!(vm.frames.last().unwrap().wait_fast_interrupt);
        let main_ctx = vm.suspended_ctxs[0].as_ref().unwrap();
        assert_eq!(main_ctx.state, CtxState::Running);
        assert_eq!(
            main_ctx.frames.last().unwrap().wait_deadline,
            WaitDeadline::At(99)
        );
        assert!(!main_ctx.frames.last().unwrap().wait_fast_interrupt);
    }

    #[test]
    fn fast_forward_interrupt_requires_fast_mode_and_handles_never() {
        let mut vm = Vm::new();
        let script = load_rets(&mut vm, 2);
        vm.push_frame(script, 0, "main").unwrap();
        {
            let frame = vm.frames.last_mut().unwrap();
            frame.wait_deadline = WaitDeadline::At(1000);
            frame.wait_fast_interrupt = true;
        }
        vm.active_state = CtxState::Waiting;
        vm.wake_waiting_contexts(100);
        assert_eq!(vm.active_state, CtxState::Waiting);
        assert_eq!(
            vm.frames.last().unwrap().wait_deadline,
            WaitDeadline::At(1000)
        );
        assert!(vm.frames.last().unwrap().wait_fast_interrupt);
        {
            let frame = vm.frames.last_mut().unwrap();
            frame.wait_deadline = WaitDeadline::Never;
        }
        vm.native_mode_bits = 0b001;
        vm.wake_waiting_contexts(100);
        assert_eq!(vm.active_state, CtxState::Running);
        assert_eq!(vm.frames.last().unwrap().wait_deadline, WaitDeadline::At(99));
        assert!(!vm.frames.last().unwrap().wait_fast_interrupt);
    }

    #[test]
    fn fast_forward_cancels_main_wait_syscall() {
        let mut vm = Vm::new();
        let mut code = Vec::new();
        code.extend_from_slice(&0x800u16.to_le_bytes());
        code.extend_from_slice(&1000i32.to_le_bytes());
        code.extend_from_slice(&0x834u16.to_le_bytes());
        code.extend_from_slice(&0xCF35F0E3u32.to_le_bytes());
        code.extend_from_slice(&1i16.to_le_bytes());
        code.extend_from_slice(&0x82Bu16.to_le_bytes());
        let script = vm.load_script(code);
        vm.push_frame(script, 0, "wait").unwrap();
        let mut host = TestHost::new();
        host.now = 100;
        host.cooperative = true;
        assert_eq!(vm.step(&mut host).unwrap(), StepResult::Continue);
        assert_eq!(vm.step(&mut host).unwrap(), StepResult::Waiting);
        assert_eq!(
            vm.frames.last().unwrap().wait_deadline,
            WaitDeadline::At(1100)
        );
        vm.frames.last_mut().unwrap().wait_fast_interrupt = true;
        vm.active_state = CtxState::Waiting;
        vm.native_mode_bits = 0b001;
        let signal = vm.schedule(&mut host, 16).unwrap();
        assert_eq!(signal, SchedSignal::RootExited);
        assert!(vm.frames.is_empty());
        assert_eq!(vm.stack.len(), 1);
    }
}
