use crate::exec::VmError;
use crate::host::Host;
use super::inner::InnerOutcome;
pub(super) const HASHES: &[u32] = &[
    0x10DB0A43, 0xCD00D280, 0x9627DDC3, 0xEDEFB0E0, 0xEDEFB0B0, 0x718EF651, 0x1E24E1B6,
];
enum EntryResolution {
    MainOffset,
    ByHash(u32),
}
impl crate::exec::Vm {
    pub(super) fn handle_inner_scene<H: Host>(
        &mut self,
        hash: u32,
        count: usize,
        has_retval: bool,
        host: &mut H,
    ) -> Option<Result<InnerOutcome, VmError>> {
        match hash {
            0x10DB0A43 | 0xCD00D280 => {
                Some(
                    self
                        .inner_scene_load(
                            count,
                            has_retval,
                            host,
                            "scene_load_script",
                            EntryResolution::MainOffset,
                            false,
                        ),
                )
            }
            0x9627DDC3 => {
                let offset_hash = self
                    .stack
                    .peek_from_top(1)
                    .map(|v| v.bits as i32 as u32)
                    .unwrap_or(0);
                Some(
                    self
                        .inner_scene_load(
                            count,
                            has_retval,
                            host,
                            "scene_load_with_offset",
                            EntryResolution::ByHash(offset_hash),
                            false,
                        ),
                )
            }
            0xEDEFB0E0 | 0xEDEFB0B0 => {
                let entry_hash = self
                    .stack
                    .peek_from_top(1)
                    .and_then(|v| v.as_str_bytes().map(crate::formats_crc32))
                    .unwrap_or(0);
                Some(
                    self
                        .inner_scene_load(
                            count,
                            has_retval,
                            host,
                            "scene_load_script_c",
                            EntryResolution::ByHash(entry_hash),
                            false,
                        ),
                )
            }
            0x718EF651 => {
                Some(
                    self
                        .inner_scene_load(
                            count,
                            has_retval,
                            host,
                            "scene_jump_load",
                            EntryResolution::MainOffset,
                            true,
                        ),
                )
            }
            0x1E24E1B6 => Some(self.inner_exec_func(count)),
            _ => None,
        }
    }
    fn inner_exec_func(&mut self, count: usize) -> Result<InnerOutcome, VmError> {
        if count == 0 {
            return Err(VmError::StackUnderflow);
        }
        let sp = self.stack.len();
        let base = sp.saturating_sub(count);
        let Some(entry_hash) = self
            .stack
            .peek()
            .and_then(crate::value::Value::as_int)
            .map(|value| value as u32) else {
            return Err(
                VmError::Other("$exec_func requires an integer function hash".to_owned()),
            );
        };
        let from_script = self.frames.last().map(|frame| frame.script_idx).unwrap_or(0);
        let ip = self.current_ip().unwrap_or(0);
        let forwarded_args: Vec<crate::value::Value> = if sp > base + 1 {
            self.stack.as_slice()[base..sp - 1].to_vec()
        } else {
            Vec::new()
        };
        let (script_idx, entry_offset) = self
            .resolve_entry_global(entry_hash)
            .ok_or(VmError::UnknownEntryHash { hash: entry_hash, from_script, ip })?;
        eprintln!(
            "[SCRIPT] exec_func entry_hash=0x{:08X} → script_idx={} offset=0x{:X} forwarded={}",
            entry_hash, script_idx, entry_offset, forwarded_args.len()
        );
        self.reset_active_context_to_entry(
            script_idx,
            entry_offset,
            forwarded_args,
            format!("exec-func@0x{entry_offset:06X}"),
        )?;
        Ok(InnerOutcome::SelfManaged)
    }
    fn inner_scene_load<H: Host>(
        &mut self,
        count: usize,
        _has_retval: bool,
        host: &mut H,
        kind: &str,
        resolution: EntryResolution,
        reset_current: bool,
    ) -> Result<InnerOutcome, VmError> {
        let name_val = match self.stack.peek().cloned() {
            Some(v) => v,
            None => return Err(VmError::StackUnderflow),
        };
        let mut name_bytes = name_val.as_str_bytes().unwrap_or(&[]).to_vec();
        while name_bytes.last() == Some(&0) {
            name_bytes.pop();
        }
        self.stack.pop();
        let pops_second = matches!(resolution, EntryResolution::ByHash(_));
        if pops_second {
            self.stack.pop();
        }
        let name_str = {
            let (cow, _, _) = encoding_rs::SHIFT_JIS.decode(&name_bytes);
            cow.into_owned()
        };
        let log_extra = match &resolution {
            EntryResolution::MainOffset => String::new(),
            EntryResolution::ByHash(h) => format!(" entry_hash=0x{:08X}", h),
        };
        eprintln!("[SCRIPT] {} name={:?}{}", kind, name_str, log_extra);
        if let Some(loaded) = host.load_script(&name_str) {
            let main_offset = loaded.main_offset as usize;
            let entries: Vec<crate::exec::ScriptEntry> = loaded
                .entries
                .iter()
                .map(|&(hash, off)| crate::exec::ScriptEntry {
                    name_hash: hash,
                    offset: off,
                })
                .collect();
            let script_idx = self
                .load_script_with_entries_named_readmarks_crc(
                    loaded.code,
                    entries,
                    Some(name_bytes),
                    loaded.line_count,
                    loaded.code_crc32,
                    loaded.main_offset,
                );
            let (entry_offset, resolution_label) = match resolution {
                EntryResolution::MainOffset => (main_offset, "main_offset".to_string()),
                EntryResolution::ByHash(hash) => {
                    let Some(entry) = self
                        .script_entries(script_idx)
                        .iter()
                        .find(|entry| entry.name_hash == hash) else {
                        return Err(VmError::UnknownEntryHash {
                            hash,
                            from_script: script_idx,
                            ip: 0,
                        });
                    };
                    (entry.offset as usize, format!("hash:0x{:08X}", hash))
                }
            };
            let caller_sp = self.stack.len();
            let consumed = if pops_second { 2 } else { 1 };
            let forwarded = count.saturating_sub(consumed);
            if reset_current {
                let start = caller_sp.saturating_sub(forwarded);
                let forwarded_args = self.stack.as_slice()[start..caller_sp].to_vec();
                self.reset_active_context_to_entry(
                    script_idx,
                    entry_offset,
                    forwarded_args,
                    format!("scene-reset@0x{entry_offset:06X}"),
                )?;
            } else {
                self.exec_call(
                    script_idx,
                    self.current_ip().unwrap_or(0),
                    entry_offset,
                    caller_sp,
                    0,
                    forwarded as i16,
                )?;
            }
            eprintln!(
                "[SCRIPT] → entered {:?} script_idx={} entry_offset=0x{:X} ({})",
                name_str, script_idx, entry_offset, resolution_label
            );
        } else {
            eprintln!(
                "[SCRIPT] ⚠ {:?} could not be loaded by host; continuing (trace-noop)",
                name_str
            );
        }
        Ok(InnerOutcome::SelfManaged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::{CtxPhase, ScriptEntry, StepResult, Vm};
    use crate::host::TraceHost;
    use crate::value::Value;

    const TARGET_HASH: u32 = 0x1234_5678;

    fn entry_code() -> Vec<u8> {
        let mut code = Vec::new();
        code.extend_from_slice(&0x800u16.to_le_bytes());
        code.extend_from_slice(&42i32.to_le_bytes());
        code.extend_from_slice(&0x82Bu16.to_le_bytes());
        code
    }

    #[test]
    fn exec_func_replaces_context_and_preserves_globals() {
        let mut vm = Vm::new();
        let caller = vm.load_script(vec![0x2B, 0x08]);
        vm.push_frame(caller, 0, "caller").unwrap();
        let target = vm.load_script_with_entries(
            entry_code(),
            vec![ScriptEntry { name_hash: TARGET_HASH, offset: 0 }],
        );
        vm.set_system_global_int(0x7777, 9);
        vm.stack.push(Value::string(b"param".to_vec()));
        vm.stack.push(Value::int(TARGET_HASH as i32));
        let mut host = TraceHost;
        let outcome = vm
            .handle_inner_scene(0x1E24E1B6, 2, false, &mut host)
            .unwrap()
            .unwrap();
        assert!(matches!(outcome, InnerOutcome::SelfManaged));
        assert_eq!(vm.frames.len(), 1);
        assert_eq!(vm.frames[0].script_idx, target);
        assert_eq!(vm.frames[0].cursor.ip, 0);
        assert_eq!(vm.frames[0].param_count, 1);
        assert_eq!(vm.active_phase, CtxPhase::Initial);
        assert_eq!(
            vm.system_global_value(0x7777).and_then(Value::as_int), Some(9)
        );
        assert_eq!(
            vm.stack.slot(1).and_then(Value::as_str_bytes),
            Some(b"param".as_slice())
        );
        assert_eq!(vm.stack.slot(2).and_then(Value::as_int), Some(1));
        assert_eq!(vm.stack.len(), 3);
        assert_eq!(vm.step(&mut host).unwrap(), StepResult::Continue);
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(42));
        assert_eq!(vm.step(&mut host).unwrap(), StepResult::Returned);
    }

    #[test]
    fn exec_func_reports_unknown_entry_hash() {
        let mut vm = Vm::new();
        let caller = vm.load_script(vec![0x2B, 0x08]);
        vm.push_frame(caller, 0, "caller").unwrap();
        vm.stack.push(Value::int(0xDEAD_BEEF_u32 as i32));
        let mut host = TraceHost;
        let error = vm
            .handle_inner_scene(0x1E24E1B6, 1, false, &mut host)
            .unwrap()
            .unwrap_err();
        assert!(matches!(
            error,
            VmError::UnknownEntryHash { hash: 0xDEAD_BEEF, .. }
        ));
        assert_eq!(vm.frames.len(), 1);
    }
}
