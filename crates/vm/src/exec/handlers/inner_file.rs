use crate::host::Host;
use crate::value::Value;
use super::inner::InnerOutcome;
pub(super) const HASHES: &[u32] = &[
    0x2539D212, 0x55232561, 0x6008BEBB, 0xD3C06820, 0xD6333B3C,
    0xDCA7DA63, 0xE4E3B40D, 0xE8A6A59F, 0x63B8CB23, 0xD1921ED9,
];
impl crate::exec::Vm {
    pub(super) fn handle_inner_file<H: Host>(
        &mut self,
        hash: u32,
        count: usize,
        _has_retval: bool,
        host: &mut H,
        args: &[Value],
    ) -> Option<Result<InnerOutcome, crate::exec::VmError>> {
        match hash {
            0xD3C06820 => {
                let name = top_str(args, count, 0);
                let exists = host.file_exists(name);
                eprintln!(
                    "[FILE] exists {:?} → {}", String::from_utf8_lossy(name), exists
                );
                self.stack.push(Value::int(if exists { 1 } else { 0 }));
                Some(Ok(InnerOutcome::Normal))
            }
            0xE4E3B40D => {
                let name = top_str(args, count, 0);
                let handle = host.file_open(name);
                self.stack.push(Value::int(handle as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x55232561 => {
                let handle = top_int(args, count, 0).max(0) as u32;
                let token = host.file_readline(handle).unwrap_or_default();
                self.stack.push(Value::string(token));
                Some(Ok(InnerOutcome::Normal))
            }
            0x2539D212 => {
                let handle = top_int(args, count, 0).max(0) as u32;
                let token = host.file_readline(handle).unwrap_or_default();
                let n = crate::strings::parse_atoi_with_mode(
                    &token,
                    self.controls.integer_parse,
                );
                self.stack.push(Value::int(n));
                Some(Ok(InnerOutcome::Normal))
            }
            0xE8A6A59F => {
                let handle = top_int(args, count, 0).max(0) as u32;
                let line = host.file_readline_raw(handle).unwrap_or_default();
                self.stack.push(Value::string(line));
                Some(Ok(InnerOutcome::Normal))
            }
            0x6008BEBB => {
                let handle = top_int(args, count, 0).max(0) as u32;
                let line = host.file_readline_raw(handle).unwrap_or_default();
                self.stack.push(Value::string(line));
                Some(Ok(InnerOutcome::Normal))
            }
            0xDCA7DA63 => {
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD6333B3C => {
                let handle = top_int(args, count, 0).max(0) as u32;
                host.file_close(handle);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xD1921ED9 => {
                let name = top_str(args, count, 0);
                let handle = host.file_write_open(name);
                eprintln!(
                    "[FILE] write_open {:?} → {}", String::from_utf8_lossy(name), handle
                );
                self.stack.push(Value::int(handle as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x63B8CB23 => {
                let handle = top_int(args, count, 0).max(0) as u32;
                let text = top_str(args, count, 1);
                let result = host.file_puts(handle, text);
                eprintln!(
                    "[FILE] puts handle={} {:?} → {}", handle,
                    String::from_utf8_lossy(text), result
                );
                self.stack.push(Value::int(result));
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
fn top_int(args: &[Value], count: usize, n: usize) -> i32 {
    from_top(args, count, n).and_then(|v| v.as_int()).unwrap_or(0)
}
fn top_str(args: &[Value], count: usize, n: usize) -> &[u8] {
    from_top(args, count, n).and_then(|v| v.as_str_bytes()).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::TraceHost;

    struct WriteHost {
        next_handle: u32,
        puts_result: i32,
        opened: Vec<Vec<u8>>,
        puts: Vec<(u32, Vec<u8>)>,
        closed: Vec<u32>,
    }
    impl Host for WriteHost {
        fn file_write_open(&mut self, name: &[u8]) -> u32 {
            self.opened.push(name.to_vec());
            let handle = self.next_handle;
            self.next_handle += 1;
            handle
        }
        fn file_puts(&mut self, handle: u32, text: &[u8]) -> i32 {
            self.puts.push((handle, text.to_vec()));
            self.puts_result
        }
        fn file_close(&mut self, handle: u32) {
            self.closed.push(handle);
        }
    }

    fn call(vm: &mut crate::exec::Vm, host: &mut impl Host, hash: u32, args: &[Value]) -> Value {
        let count = args.len();
        let stack_order: Vec<Value> = args.iter().rev().cloned().collect();
        for value in &stack_order {
            vm.stack.push(value.clone());
        }
        let outcome = vm
            .handle_inner_file(hash, count, false, host, &stack_order)
            .expect("file hash handled")
            .expect("file handler succeeds");
        assert!(matches!(outcome, InnerOutcome::Normal));
        let result = vm.stack.peek().cloned().expect("result");
        vm.stack.truncate(0);
        result
    }

    #[test]
    fn file_write_open_and_puts_forward_to_host() {
        let mut vm = crate::exec::Vm::new();
        let mut host = WriteHost {
            next_handle: 3,
            puts_result: 3,
            opened: Vec::new(),
            puts: Vec::new(),
            closed: Vec::new(),
        };
        let handle = call(
            &mut vm,
            &mut host,
            0xD1921ED9,
            &[Value::string(b"log.txt".to_vec())],
        );
        assert_eq!(handle.as_int(), Some(3));
        assert_eq!(host.opened, vec![b"log.txt".to_vec()]);
        let result = call(
            &mut vm,
            &mut host,
            0x63B8CB23,
            &[Value::int(3), Value::string(b"hello\0tail".to_vec())],
        );
        assert_eq!(result.as_int(), Some(3));
        assert_eq!(host.puts, vec![(3, b"hello\0tail".to_vec())]);
        let closed = call(&mut vm, &mut host, 0xD6333B3C, &[Value::int(3)]);
        assert_eq!(closed.as_int(), Some(0));
        assert_eq!(host.closed, vec![3]);
    }

    #[test]
    fn file_write_failures_keep_emulator_sentinels() {
        let mut vm = crate::exec::Vm::new();
        let mut host = TraceHost;
        let opened = call(
            &mut vm,
            &mut host,
            0xD1921ED9,
            &[Value::string(b"log.txt".to_vec())],
        );
        assert_eq!(opened.as_int(), Some(0));
        let failed = call(
            &mut vm,
            &mut host,
            0x63B8CB23,
            &[Value::int(9), Value::string(b"line".to_vec())],
        );
        assert_eq!(failed.as_int(), Some(-1));
    }
}

