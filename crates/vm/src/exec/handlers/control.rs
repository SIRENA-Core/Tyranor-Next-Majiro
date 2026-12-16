use crate::cursor::Cursor;
use crate::exec::{CallFrame, CtxPhase, StepResult, VmError, WaitDeadline};
use crate::value::Value;
impl crate::exec::Vm {
    pub(crate) fn resolve_entry_global(&self, hash: u32) -> Option<(usize, usize)> {
        let caller_script = self.frames.last().map(|frame| frame.script_idx);
        if let Some(idx) = caller_script {
            if let Some(off) = self
                .scripts[idx]
                .entries
                .iter()
                .find(|entry| entry.name_hash == hash)
                .map(|entry| entry.offset as usize)
            {
                return Some((idx, off));
            }
        }
        for (idx, script) in self.scripts.iter().enumerate() {
            if Some(idx) == caller_script {
                continue;
            }
            if let Some(off) = script
                .entries
                .iter()
                .find(|e| e.name_hash == hash)
                .map(|e| e.offset as usize)
            {
                return Some((idx, off));
            }
        }
        None
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn exec_call(
        &mut self,
        script_idx: usize,
        caller_return_ip: usize,
        target_offset: usize,
        caller_sp: usize,
        cleanup_mode: u32,
        param_count: i16,
    ) -> Result<(), VmError> {
        let code_ptr: *const [u8] = self.scripts[script_idx].code.as_ref();
        let code: &'static [u8] = unsafe { &*code_ptr };
        if target_offset > code.len() {
            return Err(
                VmError::Other(
                    format!(
                        "CALL target offset 0x{:X} beyond code len 0x{:X}",
                        target_offset, code.len()
                    ),
                ),
            );
        }
        let marker = Value::int(param_count as i32);
        self.stack.push(marker);
        let entry_sp = caller_sp + 1;
        let stack_base = entry_sp;
        self.frames
            .push(CallFrame {
                cursor: Cursor::new(code, target_offset),
                script_idx,
                entry_sp,
                stack_base,
                cleanup_mode,
                script_marker: 0,
                param_count,
                label: format!("call@0x{:06X}", target_offset),
                jump_target_a: None,
                jump_target_b: None,
                jump_target_c: None,
                jump_target_a_sp: None,
                jump_target_b_sp: None,
                jump_target_c_sp: None,
                branch4: None,
                destructor_target: None,
                destructor_in_progress: false,
                destructor_return: None,
                force_return: false,
                wait_deadline: crate::exec::WaitDeadline::None,
                wait_present_epoch: None,
                wait_fast_interrupt: false,
                text_line_pending: false,
                reflow: None,
            });
        let _ = caller_return_ip;
        Ok(())
    }
    pub(crate) fn exec_ret(&mut self) -> Result<StepResult, VmError> {
        let pending_destructor = self.frames.last().and_then(|frame| {
            (!frame.destructor_in_progress)
                .then_some(frame.destructor_target)
                .flatten()
                .map(|target| {
                    (
                        target,
                        frame.entry_sp,
                        frame.cursor.code.len(),
                        frame.cursor.ip,
                    )
                })
        });
        if let Some((target, entry_sp, code_len, from)) = pending_destructor {
            if target > code_len {
                return Err(VmError::InvalidJump { from, target, len: code_len });
            }
            let return_value = if self.stack.len() > entry_sp {
                self.stack.pop().unwrap_or_else(|| Value::int(0))
            } else {
                Value::int(0)
            };
            if let Some(frame) = self.frames.last_mut() {
                frame.destructor_target = None;
                frame.destructor_return = Some(return_value);
                frame.destructor_in_progress = true;
                frame.force_return = false;
                frame.wait_deadline = WaitDeadline::None;
                frame.wait_fast_interrupt = false;
                frame.cursor.ip = target;
            }
            return Ok(StepResult::Continue);
        }
        let callee = match self.frames.pop() {
            Some(f) => f,
            None => return Ok(StepResult::Exited),
        };
        let cleanup_mode = callee.cleanup_mode;
        if self.frames.is_empty() {
            if !self.is_root_ctx() || self.active_phase != CtxPhase::Initial {
                match self.active_phase {
                    CtxPhase::Initial | CtxPhase::TransitionRequested => {
                        self.frames.push(callee);
                        self.active_phase = CtxPhase::TransitionRequested;
                    }
                    CtxPhase::Cleanup => {
                        self.active_phase = CtxPhase::CleanupReturned;
                    }
                    CtxPhase::Finalizer => {
                        self.active_phase = CtxPhase::Dead;
                    }
                    CtxPhase::CleanupReturned | CtxPhase::Dead => {}
                }
                self.process_active_context_phase();
                return Ok(StepResult::Returned);
            }
            let marker_slot = callee.entry_sp;
            while self.stack.len() > marker_slot {
                self.stack.pop();
            }
            return Ok(StepResult::Returned);
        }
        let marker_slot = callee.entry_sp.saturating_sub(1);
        let caller_slot = marker_slot.saturating_sub(callee.param_count.max(0) as usize);
        if cleanup_mode == 0 {
            let return_value = if callee.destructor_in_progress {
                callee.destructor_return.clone().unwrap_or_else(|| Value::int(0))
            } else if self.stack.len() > callee.entry_sp {
                self.stack.pop().expect("len > entry_sp")
            } else {
                Value::int(0)
            };
            while self.stack.len() > caller_slot {
                self.stack.pop();
            }
            self.stack.push(return_value);
        } else {
            while self.stack.len() > caller_slot {
                self.stack.pop();
            }
        }
        Ok(StepResult::Continue)
    }
}

