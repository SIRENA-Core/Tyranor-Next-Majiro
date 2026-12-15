use crate::exec::VmError;
use crate::host::{DialogButton, DialogResponse, Host};
use crate::value::Value;
use super::helpers::InnerArgs;
use super::inner::InnerOutcome;
pub(super) const HASHES: &[u32] = &[
    0x4D2D4277, 0x0D141855, 0x693D9729, 0xE218BA5F, 0x67444F84, 0x1576CCEC, 0x5F7FFD3B,
    0xD0F4B51A, 0xEDFD552C, 0x8DC0D2CD, 0x253982F4, 0xDF644F85, 0xB5551FDF, 0x65D3B77C,
    0x4020C370, 0x7F01F772, 0x86F0F608, 0x8FE5D6E7, 0x45ACD4A7, 0x140C298E, 0x0692314A,
    0xA2E45C9C, 0xEDB64309, 0x8F874E29, 0x3CBA6309, 0xB3FFDFFA, 0x15D07DF8, 0x1F9F3D5A,
    0xC692BE76, 0xBFA74901,
];
impl crate::exec::Vm {
    pub(super) fn handle_inner_dialogs<H: Host>(
        &mut self,
        hash: u32,
        count: usize,
        _has_retval: bool,
        host: &mut H,
        args: &[Value],
    ) -> Option<Result<InnerOutcome, VmError>> {
        let args = InnerArgs::new(args, count);
        let result = match hash {
            0x4D2D4277 => self.show_dialog(host, 0, args),
            0x0D141855 => self.show_dialog(host, 1, args),
            0x693D9729 => self.show_dialog(host, 4, args),
            0xE218BA5F => self.show_dialog(host, 5, args),
            0x67444F84 => self.show_dialog(host, 32, args),
            0x1576CCEC => self.show_dialog(host, 33, args),
            0x5F7FFD3B => self.show_dialog(host, 36, args),
            0xD0F4B51A => self.show_dialog(host, 48, args),
            0xEDFD552C => self.show_dialog(host, 49, args),
            0x8DC0D2CD => self.show_dialog(host, 52, args),
            0x253982F4 => self.show_dialog(host, 37, args),
            0xDF644F85 => self.suppress_error_dialog(16),
            0xB5551FDF => self.suppress_error_dialog(17),
            0x65D3B77C => self.suppress_error_dialog(20),
            0x4020C370 => self.suppress_error_dialog(21),
            0x7F01F772 => {
                let message = args.cstr(0).to_vec();
                let caption = if args.len() >= 2 { args.cstr(1).to_vec() } else { Vec::new() };
                let response = host.message_dialog(0x0001_0001, &caption, &message, None);
                let input = response.input.split(|&byte| byte == 0).next().unwrap_or(&[]).to_vec();
                self.stack.push(Value::string(input));
                Ok(InnerOutcome::Normal)
            }
            0x86F0F608 => {
                self.native_mode_special = false;
                self.native_mode_bits = 0b010;
                host.set_native_mode_flags(self.native_mode_bits, false);
                self.stack.push(Value::int(0));
                Ok(InnerOutcome::Normal)
            }
            0x8FE5D6E7 => {
                host.config_store(b"UltraFastAllowed", 1);
                self.stack.push(Value::int(0));
                Ok(InnerOutcome::Normal)
            }
            0x45ACD4A7 => {
                let previous = host.config_load(b"UltraFastAllowed", 1) != 0;
                host.config_store(b"UltraFastAllowed", 0);
                self.stack.push(Value::int(i32::from(previous)));
                Ok(InnerOutcome::Normal)
            }
            0x140C298E => {
                let value = config_first(
                    host,
                    &[b"gamespeed", b"game_speed", b"GameSpeed"],
                    1,
                );
                self.stack.push(Value::int(value));
                Ok(InnerOutcome::Normal)
            }
            0x0692314A => {
                let value = config_first(host, &[b"nanido", b"Nanido"], 0);
                self.stack.push(Value::int(value));
                Ok(InnerOutcome::Normal)
            }
            0xA2E45C9C => {
                let key = ascii_lower(args.cstr(0));
                let default = args.cstr(1);
                let value = host
                    .config_load_string(&key)
                    .unwrap_or_else(|| default.to_vec());
                let value = value.split(|&byte| byte == 0).next().unwrap_or(&[]).to_vec();
                self.stack.push(Value::string(value));
                Ok(InnerOutcome::Normal)
            }
            0xEDB64309 => {
                let key = ascii_lower(args.cstr(0));
                let value = args.cstr(1).to_vec();
                if key.eq_ignore_ascii_case(b"fullscreenfit") {
                    eprintln!(
                        "[SYS] reg_write_string fullscreenfit={:?}",
                        String::from_utf8_lossy(&value)
                    );
                }
                host.config_store_string(&key, &value);
                self.stack.push(Value::int(0));
                Ok(InnerOutcome::Normal)
            }
            0x8F874E29 => {
                let result = match self.pending_save_snapshot.clone() {
                    Some(save) => {
                        if host.external_save_write(&save) {
                            0
                        } else {
                            -1
                        }
                    }
                    None => {
                        eprintln!("[SAVE] extsave rejected: no save point");
                        -1
                    }
                };
                eprintln!("[SAVE] extsave -> {result}");
                self.stack.push(Value::int(result));
                Ok(InnerOutcome::Normal)
            }
            0x3CBA6309 => {
                let result = match host.external_save_read() {
                    Some(save) => {
                        self.queue_save_restore(save);
                        0
                    }
                    None => {
                        eprintln!("[SAVE] extload failed: no external save");
                        -1
                    }
                };
                eprintln!("[SAVE] extload -> {result}");
                self.stack.push(Value::int(result));
                Ok(InnerOutcome::Normal)
            }
            0xB3FFDFFA => {
                store_voice_labels(&args, 30, "voice_setup");
                self.stack.push(Value::int(0));
                Ok(InnerOutcome::Normal)
            }
            0x15D07DF8 => {
                store_voice_labels(&args, 15, "voice_text_setup");
                self.stack.push(Value::int(0));
                Ok(InnerOutcome::Normal)
            }
            0x1F9F3D5A => {
                let index = args.int_or(0, 0).clamp(0, 29);
                let talk_female = config_first(host, &[b"talkfemale", b"TalkFemale"], 1);
                let value = if talk_female == 0 {
                    0
                } else {
                    let key = format!("voicesetuplvl{index}");
                    let alt = format!("VoiceSetupLvl{index}");
                    config_first(host, &[key.as_bytes(), alt.as_bytes()], 1000)
                };
                self.stack.push(Value::int(value));
                Ok(InnerOutcome::Normal)
            }
            0xC692BE76 => {
                let value = config_first(
                    host,
                    &[b"voicemusicdown", b"VoiceMusicdown", b"VoiceMusicDown"],
                    0,
                );
                self.stack.push(Value::int(value));
                Ok(InnerOutcome::Normal)
            }
            0xBFA74901 => {
                let value = config_first(
                    host,
                    &[b"voicemusicdownvol", b"VoiceMusicdownVol", b"VoiceMusicDownVol"],
                    500,
                );
                self.stack.push(Value::int(value));
                Ok(InnerOutcome::Normal)
            }
            _ => return None,
        };
        Some(result)
    }
    fn show_dialog<H: Host>(
        &mut self,
        host: &mut H,
        flags: u32,
        args: InnerArgs<'_>,
    ) -> Result<InnerOutcome, VmError> {
        self.native_mode_special = false;
        self.native_mode_bits = 0;
        host.set_native_mode_flags(0, false);
        let message = format_dialog_values(args);
        let response = host.message_dialog(flags, &[], &message, None);
        let value = dialog_result(flags, &response);
        self.stack.push(Value::int(value));
        Ok(InnerOutcome::Normal)
    }
    fn suppress_error_dialog(&mut self, flags: u32) -> Result<InnerOutcome, VmError> {
        let value = if flags % 16 == 0 { 0 } else { 1 };
        eprintln!("[SYS] dialog_error flags=0x{flags:X} (suppressed) -> {value}");
        self.stack.push(Value::int(value));
        Ok(InnerOutcome::Normal)
    }
}
fn dialog_result(flags: u32, response: &DialogResponse) -> i32 {
    let wanted = flags % 16;
    let affirmative = match wanted {
        1 => response.button == DialogButton::Ok,
        4 => response.button == DialogButton::Yes,
        5 => response.button == DialogButton::Retry,
        _ => false,
    };
    i32::from(wanted != 0 && affirmative)
}
fn format_dialog_values(args: InnerArgs<'_>) -> Vec<u8> {
    use crate::value::{
        TAG_FIXED_INT_ARRAY, TAG_FLOAT, TAG_INT, TAG_INT_ARRAY, TAG_STRING, TAG_STRING_ARRAY,
    };
    let mut output = Vec::new();
    for index in 0..args.len() {
        let Some(value) = args.top(index) else {
            break;
        };
        match value.type_tag {
            TAG_INT => {
                output.extend_from_slice(
                    format!("{} ", value.as_int().unwrap_or(0)).as_bytes(),
                );
            }
            TAG_FLOAT => {
                let value = value.as_float().unwrap_or(0.0);
                output.extend_from_slice(format!("{:.6} ", value).as_bytes());
            }
            TAG_STRING => {
                let bytes = value.as_str_bytes().unwrap_or(&[]);
                let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
                output.extend_from_slice(&bytes[..end]);
                output.push(b' ');
            }
            TAG_INT_ARRAY => output.extend_from_slice(b"[INT_ARRAY] "),
            TAG_FIXED_INT_ARRAY => output.extend_from_slice(b"[FIXED_ARRAY] "),
            TAG_STRING_ARRAY => output.extend_from_slice(b"[STRING_ARRAY] "),
            _ => {}
        }
    }
    output
}
fn ascii_lower(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(u8::to_ascii_lowercase).collect()
}
fn config_first<H: Host>(host: &mut H, keys: &[&[u8]], default: i32) -> i32 {
    for key in keys {
        if let Some(value) = host.config_load_optional(key) {
            return value;
        }
    }
    default
}
fn store_voice_labels(args: &InnerArgs<'_>, capacity: usize, label: &str) {
    let count = args.len().min(capacity);
    if args.len() > capacity {
        eprintln!("[SETTINGS] {label} capacity exceeded: {} > {capacity}", args.len());
    }
    let mut bytes = 0usize;
    for index in 0..count {
        if let Some(value) = args.top(index) {
            if let Some(raw) = value.as_str_bytes() {
                bytes += raw.len();
            }
        }
    }
    eprintln!("[SETTINGS] {label} labels={count} bytes={bytes}");
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::Vm;
    use crate::host::{Host, HotspotEvent};
    use std::collections::HashMap;

    struct MockHost {
        dialog_calls: Vec<(u32, Vec<u8>, Vec<u8>, Option<Vec<u8>>)>,
        response: DialogResponse,
        ints: HashMap<Vec<u8>, i32>,
        strings: HashMap<Vec<u8>, Vec<u8>>,
        native_mode: Option<(u8, bool)>,
        external_enabled: bool,
        external_writes: usize,
        external_load: Option<formats::save::SavFile>,
        voice_stops: usize,
        now: i32,
    }
    impl Default for MockHost {
        fn default() -> Self {
            Self {
                dialog_calls: Vec::new(),
                response: DialogResponse::new(DialogButton::Ok),
                ints: HashMap::new(),
                strings: HashMap::new(),
                native_mode: None,
                external_enabled: false,
                external_writes: 0,
                external_load: None,
                voice_stops: 0,
                now: 100,
            }
        }
    }
    impl Host for MockHost {
        fn message_dialog(
            &mut self,
            flags: u32,
            title: &[u8],
            text: &[u8],
            default_input: Option<&[u8]>,
        ) -> DialogResponse {
            self.dialog_calls.push((
                flags,
                title.to_vec(),
                text.to_vec(),
                default_input.map(<[u8]>::to_vec),
            ));
            self.response.clone()
        }
        fn set_native_mode_flags(&mut self, bits: u8, special: bool) {
            self.native_mode = Some((bits, special));
        }
        fn config_load(&mut self, name: &[u8], default: i32) -> i32 {
            self.ints.get(name).copied().unwrap_or(default)
        }
        fn config_load_optional(&mut self, name: &[u8]) -> Option<i32> {
            self.ints.get(name).copied()
        }
        fn config_store(&mut self, name: &[u8], value: i32) {
            self.ints.insert(name.to_vec(), value);
        }
        fn config_load_string(&mut self, name: &[u8]) -> Option<Vec<u8>> {
            self.strings.get(name).cloned()
        }
        fn config_store_string(&mut self, name: &[u8], value: &[u8]) {
            self.strings.insert(name.to_vec(), value.to_vec());
        }
        fn external_save_write(&mut self, _save: &formats::save::SavFile) -> bool {
            self.external_writes += 1;
            self.external_enabled
        }
        fn external_save_read(&mut self) -> Option<formats::save::SavFile> {
            self.external_load.take()
        }
        fn stop_all_voice_channels(&mut self) {
            self.voice_stops += 1;
        }
        fn get_timestamp(&mut self) -> i32 {
            self.now
        }
        fn cooperative_timers(&self) -> bool {
            true
        }
        fn kb_read(&mut self, _key: i32) -> bool {
            false
        }
        fn mouse_capture_poll(&mut self) -> Option<HotspotEvent> {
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
        vm.push_frame(script, 0, "dialog-test").unwrap();
        for _ in 0..=args.len() {
            vm.step(host).unwrap();
        }
        vm.stack.peek().cloned().expect("result on stack")
    }
    fn text(bytes: &[u8]) -> Value {
        Value::string(bytes.to_vec())
    }
    #[test]
    fn dialog_flags_map_buttons_to_emulator_results() {
        let cases: &[(u32, u32, DialogButton, i32, DialogButton, i32)] = &[
            (0x4D2D4277, 0, DialogButton::Ok, 0, DialogButton::Cancel, 0),
            (0x0D141855, 1, DialogButton::Ok, 1, DialogButton::Cancel, 0),
            (0x693D9729, 4, DialogButton::Yes, 1, DialogButton::No, 0),
            (0xE218BA5F, 5, DialogButton::Retry, 1, DialogButton::Cancel, 0),
            (0x67444F84, 32, DialogButton::Ok, 0, DialogButton::Cancel, 0),
            (0x1576CCEC, 33, DialogButton::Ok, 1, DialogButton::Cancel, 0),
            (0x5F7FFD3B, 36, DialogButton::Yes, 1, DialogButton::No, 0),
            (0xD0F4B51A, 48, DialogButton::Ok, 0, DialogButton::Cancel, 0),
            (0xEDFD552C, 49, DialogButton::Ok, 1, DialogButton::Cancel, 0),
            (0x8DC0D2CD, 52, DialogButton::Yes, 1, DialogButton::No, 0),
            (0x253982F4, 37, DialogButton::Retry, 1, DialogButton::Cancel, 0),
        ];
        for &(hash, flags, ok_button, ok_value, no_button, no_value) in cases {
            let mut vm = Vm::new();
            let mut host = MockHost::default();
            host.response = DialogResponse::new(ok_button);
            let value = call(&mut vm, &mut host, hash, &[text(b"hello")]);
            assert_eq!(value.as_int(), Some(ok_value), "hash {hash:08X}");
            assert_eq!(host.dialog_calls.len(), 1);
            assert_eq!(host.dialog_calls[0].0, flags, "hash {hash:08X}");
            assert_eq!(host.dialog_calls[0].2, b"hello ");
            assert_eq!(vm.native_mode_bits, 0);
            assert_eq!(vm.native_mode_special, false);
            assert_eq!(host.native_mode, Some((0, false)));
            let mut vm = Vm::new();
            let mut host = MockHost::default();
            host.response = DialogResponse::new(no_button);
            let value = call(&mut vm, &mut host, hash, &[text(b"hello")]);
            assert_eq!(value.as_int(), Some(no_value), "hash {hash:08X} negative");
            assert_eq!(host.dialog_calls[0].0, flags, "hash {hash:08X}");
        }
    }
    #[test]
    fn dialog_formats_all_arguments_in_source_order() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        let _ = call(
            &mut vm,
            &mut host,
            0x4D2D4277,
            &[Value::int(7), text(b"abc"), Value::int(2)],
        );
        assert_eq!(host.dialog_calls.len(), 1);
        assert_eq!(host.dialog_calls[0].0, 0);
        assert_eq!(host.dialog_calls[0].2, b"7 abc 2 ");
    }
    #[test]
    fn error_dialogs_are_suppressed_in_production() {
        for &(hash, expected) in &[
            (0xDF644F85, 0),
            (0xB5551FDF, 1),
            (0x65D3B77C, 1),
            (0x4020C370, 1),
        ] {
            let mut vm = Vm::new();
            let mut host = MockHost::default();
            let value = call(&mut vm, &mut host, hash, &[text(b"oops")]);
            assert_eq!(value.as_int(), Some(expected), "hash {hash:08X}");
            assert!(host.dialog_calls.is_empty());
            assert_eq!(host.native_mode, None);
        }
    }
    #[test]
    fn dialog_input_returns_host_bytes_without_resetting_modes() {
        let mut vm = Vm::new();
        vm.native_mode_bits = 0b001;
        let mut host = MockHost::default();
        host.response = DialogResponse {
            button: DialogButton::Ok,
            input: b"typed\0tail".to_vec(),
        };
        let value = call(
            &mut vm,
            &mut host,
            0x7F01F772,
            &[text(b"name?"), text(b"caption")],
        );
        assert_eq!(value.as_str_bytes(), Some(b"typed".as_slice()));
        assert_eq!(host.dialog_calls.len(), 1);
        assert_eq!(host.dialog_calls[0].0, 0x0001_0001);
        assert_eq!(host.dialog_calls[0].1, b"caption");
        assert_eq!(host.dialog_calls[0].2, b"name?");
        assert_eq!(vm.native_mode_bits, 0b001);
        assert_eq!(host.native_mode, None);
    }
    #[test]
    fn settings_fast_ultra_and_registry_syscalls() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        assert_eq!(call(&mut vm, &mut host, 0x0692314A, &[]).as_int(), Some(0));
        host.ints.insert(b"nanido".to_vec(), 2);
        assert_eq!(call(&mut vm, &mut host, 0x0692314A, &[]).as_int(), Some(2));
        assert_eq!(call(&mut vm, &mut host, 0x140C298E, &[]).as_int(), Some(1));
        host.ints.insert(b"gamespeed".to_vec(), 3);
        assert_eq!(call(&mut vm, &mut host, 0x140C298E, &[]).as_int(), Some(3));
        assert_eq!(call(&mut vm, &mut host, 0x86F0F608, &[]).as_int(), Some(0));
        assert_eq!(vm.native_mode_bits, 0b010);
        assert_eq!(host.native_mode, Some((0b010, false)));
        assert_eq!(call(&mut vm, &mut host, 0x8FE5D6E7, &[]).as_int(), Some(0));
        assert_eq!(call(&mut vm, &mut host, 0x45ACD4A7, &[]).as_int(), Some(1));
        assert_eq!(call(&mut vm, &mut host, 0x45ACD4A7, &[]).as_int(), Some(0));
        assert_eq!(call(&mut vm, &mut host, 0x8FE5D6E7, &[]).as_int(), Some(0));
        assert_eq!(call(&mut vm, &mut host, 0x45ACD4A7, &[]).as_int(), Some(1));
        assert_eq!(
            call(
                &mut vm,
                &mut host,
                0xEDB64309,
                &[text(b"Key"), text(b"Value\0tail")],
            )
            .as_int(),
            Some(0)
        );
        assert_eq!(host.strings.get(b"key".as_slice()), Some(&b"Value".to_vec()));
        assert_eq!(
            call(&mut vm, &mut host, 0xA2E45C9C, &[text(b"KEY")]).as_str_bytes(),
            Some(b"Value".as_slice())
        );
        assert_eq!(
            call(&mut vm, &mut host, 0xA2E45C9C, &[text(b"missing"), text(b"dflt")])
                .as_str_bytes(),
            Some(b"dflt".as_slice())
        );
        assert_eq!(
            call(&mut vm, &mut host, 0xBFA74901, &[]).as_int(),
            Some(500)
        );
        host.ints.insert(b"voicemusicdownvol".to_vec(), 300);
        assert_eq!(
            call(&mut vm, &mut host, 0xBFA74901, &[]).as_int(),
            Some(300)
        );
        assert_eq!(
            call(&mut vm, &mut host, 0x1F9F3D5A, &[Value::int(5)]).as_int(),
            Some(1000)
        );
        host.ints.insert(b"voicesetuplvl5".to_vec(), 800);
        assert_eq!(
            call(&mut vm, &mut host, 0x1F9F3D5A, &[Value::int(5)]).as_int(),
            Some(800)
        );
        host.ints.insert(b"talkfemale".to_vec(), 0);
        assert_eq!(
            call(&mut vm, &mut host, 0x1F9F3D5A, &[Value::int(5)]).as_int(),
            Some(0)
        );
        assert_eq!(
            call(&mut vm, &mut host, 0xB3FFDFFA, &[text(b"a"), text(b"b")]).as_int(),
            Some(0)
        );
    }
    #[test]
    fn external_save_roundtrip_hooks() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        assert_eq!(call(&mut vm, &mut host, 0x8F874E29, &[]).as_int(), Some(-1));
        assert_eq!(host.external_writes, 0);
        vm.pending_save_snapshot = Some(formats::save::SavFile::default());
        host.external_enabled = false;
        assert_eq!(call(&mut vm, &mut host, 0x8F874E29, &[]).as_int(), Some(-1));
        assert_eq!(host.external_writes, 1);
        host.external_enabled = true;
        assert_eq!(call(&mut vm, &mut host, 0x8F874E29, &[]).as_int(), Some(0));
        assert_eq!(call(&mut vm, &mut host, 0x3CBA6309, &[]).as_int(), Some(-1));
        host.external_load = Some(formats::save::SavFile::default());
        assert_eq!(call(&mut vm, &mut host, 0x3CBA6309, &[]).as_int(), Some(0));
        assert!(vm.pending_load.is_some());
    }
    fn run_syscall_step<H: Host>(
        vm: &mut Vm,
        host: &mut H,
        hash: u32,
        args: &[Value],
    ) -> crate::exec::StepResult {
        let mut code = Vec::new();
        for value in args.iter().rev() {
            encode_arg(&mut code, value);
        }
        code.extend_from_slice(&0x834u16.to_le_bytes());
        code.extend_from_slice(&hash.to_le_bytes());
        code.extend_from_slice(&(args.len() as i16).to_le_bytes());
        let script = vm.load_script(code);
        vm.push_frame(script, 0, "wait-test").unwrap();
        for _ in 0..args.len() {
            vm.step(host).unwrap();
        }
        vm.step(host).unwrap()
    }
    #[test]
    fn wait_marks_fast_interrupt_and_resets_when_done() {
        use crate::exec::{StepResult, WaitDeadline};
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.now = 100;
        let result = run_syscall_step(&mut vm, &mut host, 0xCF35F0E3, &[Value::int(-2)]);
        assert_eq!(result, StepResult::YieldNoPresent);
        assert!(vm.frames.last().unwrap().wait_fast_interrupt);
        assert_eq!(vm.frames.last().unwrap().wait_deadline, WaitDeadline::At(90));
        let result = vm.step(&mut host).unwrap();
        assert_eq!(result, StepResult::Continue);
        assert!(!vm.frames.last().unwrap().wait_fast_interrupt);
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));

        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.now = 100;
        let result = run_syscall_step(&mut vm, &mut host, 0xCF35F0E3, &[Value::int(0)]);
        assert_eq!(result, StepResult::YieldNoPresent);
        assert!(vm.frames.last().unwrap().wait_fast_interrupt);

        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.now = 100;
        let result = run_syscall_step(&mut vm, &mut host, 0xCF35F0E3, &[Value::int(-1)]);
        assert_eq!(result, StepResult::Waiting);
        assert!(vm.frames.last().unwrap().wait_fast_interrupt);
        assert_eq!(vm.frames.last().unwrap().wait_deadline, WaitDeadline::Never);
        vm.frames.last_mut().unwrap().wait_deadline = WaitDeadline::At(99);
        let result = vm.step(&mut host).unwrap();
        assert_eq!(result, StepResult::Continue);
        assert!(!vm.frames.last().unwrap().wait_fast_interrupt);
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));

        let mut vm = Vm::new();
        let mut host = MockHost::default();
        host.now = 100;
        let result = run_syscall_step(&mut vm, &mut host, 0xCF35F0E3, &[Value::int(25)]);
        assert_eq!(result, StepResult::Waiting);
        assert!(vm.frames.last().unwrap().wait_fast_interrupt);
        assert_eq!(vm.frames.last().unwrap().wait_deadline, WaitDeadline::At(125));
        assert_eq!(vm.step(&mut host).unwrap(), StepResult::Waiting);
        host.now = 200;
        let result = vm.step(&mut host).unwrap();
        assert_eq!(result, StepResult::Continue);
        assert!(!vm.frames.last().unwrap().wait_fast_interrupt);
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
    }
    #[test]
    fn exit_stops_voices_only_for_nonzero_arguments() {
        let mut vm = Vm::new();
        let mut host = MockHost::default();
        assert_eq!(call(&mut vm, &mut host, 0x3704C919, &[]).as_int(), Some(0));
        assert_eq!(host.voice_stops, 0);
        assert!(vm.frames.is_empty());
        assert!(!vm.scene_cycle_preserve_audio);
        assert_eq!(
            call(&mut vm, &mut host, 0x3704C919, &[Value::int(0)]).as_int(),
            Some(0)
        );
        assert_eq!(host.voice_stops, 0);
        assert!(vm.frames.is_empty());
        vm.scene_cycle_preserve_audio = false;
        assert_eq!(
            call(&mut vm, &mut host, 0x3704C919, &[Value::int(-1)]).as_int(),
            Some(0)
        );
        assert_eq!(host.voice_stops, 1);
        assert!(!vm.frames.is_empty());
        assert!(!vm.scene_cycle_preserve_audio);
        assert_eq!(
            call(&mut vm, &mut host, 0x3704C919, &[Value::int(1)]).as_int(),
            Some(0)
        );
        assert_eq!(host.voice_stops, 2);
        assert!(vm.frames.is_empty());
        assert!(vm.scene_cycle_preserve_audio);
    }
}
