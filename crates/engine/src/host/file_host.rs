use super::*;
/// 写句柄复用 `TextFile`（host.rs 不新增字段）：`cursor` 取该哨兵标记可写句柄，
/// `pending_tail` 存 SaveStore 键，`data` 存已累计的写入文本（对应 emulator 的 `file.text`）。
const WRITE_HANDLE_CURSOR: usize = usize::MAX;
const SCRIPT_OUTPUT_PREFIX: &str = "script-output-";
const SCRIPT_OUTPUT_LIMIT: usize = 64 * 1024 * 1024;
/// `$file_write_open`/`$file_puts` 只接受可写存档区中的扁平文件名：
/// 拒绝绝对路径、路径分隔符、盘符、`..` 与 Windows 尾点/空格（emulator `GameBridge.java:scriptFile`）。
fn script_output_key(name: &str) -> Option<String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains("..")
        || name.ends_with('.')
        || name.ends_with(' ')
        || name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
    {
        return None;
    }
    Some(format!("{SCRIPT_OUTPUT_PREFIX}{name}"))
}
fn script_output_name(name: &[u8]) -> Option<String> {
    script_output_key(&sjis_to_string(name))
}
impl EngineHost {
    pub(super) fn file_exists_impl(&mut self, name: &[u8]) -> bool {
        resource_candidates(name)
            .into_iter()
            .any(|candidate| self.vfs.exists(&candidate))
    }
    pub(super) fn file_open_impl(&mut self, name: &[u8]) -> u32 {
        let mut name_str = sjis_to_string(name);
        if name_str.is_empty() {
            name_str = "sysdata.cfg".to_string();
        }
        if let Some(key) = script_output_key(&name_str) {
            match self.storage.read(&key) {
                Ok(Some(data)) => {
                    let handle = self.alloc_handle();
                    eprintln!(
                        "[FILE] opened script output {:?} → handle {} ({} bytes)",
                        name_str, handle, data.len()
                    );
                    self.text_files.insert(
                        handle,
                        TextFile {
                            data,
                            cursor: 0,
                            pending_tail: None,
                        },
                    );
                    return handle;
                }
                Ok(None) => {}
                Err(error) => {
                    eprintln!("[FILE] failed to read script output {:?}: {}", key, error);
                }
            }
        }
        if let Some(data) = self
            .patch
            .as_ref()
            .and_then(|patch| patch.file_override(&name_str))
        {
            let handle = self.alloc_handle();
            eprintln!(
                "[PATCH] file override {:?} → handle {} ({} bytes)", name_str, handle,
                data.len()
            );
            self.text_files
                .insert(
                    handle,
                    TextFile {
                        data,
                        cursor: 0,
                        pending_tail: None,
                    },
                );
            return handle;
        }
        let mut located = self.vfs.find(&name_str).map(|data| (name_str.clone(), data));
        if located.is_none() {
            for candidate in resource_candidates(name) {
                if candidate == name_str {
                    continue;
                }
                if let Some(data) = self.vfs.find(&candidate) {
                    located = Some((candidate, data));
                    break;
                }
            }
        }
        match located {
            Some((resolved, data)) => {
                let handle = self.alloc_handle();
                eprintln!(
                    "[FILE] opened {:?} → handle {} ({} bytes)", resolved, handle, data
                    .len()
                );
                self.text_files
                    .insert(
                        handle,
                        TextFile {
                            data,
                            cursor: 0,
                            pending_tail: None,
                        },
                    );
                handle
            }
            None => {
                eprintln!("[FILE] not found {:?}", name_str);
                0
            }
        }
    }
    pub(super) fn file_readline_impl(&mut self, handle: u32) -> Option<Vec<u8>> {
        let file = self.text_files.get_mut(&handle)?;
        if file.cursor == WRITE_HANDLE_CURSOR {
            return None;
        }
        loop {
            let line = match file.pending_tail.take() {
                Some(tail) => tail,
                None => read_next_line(&file.data, &mut file.cursor)?,
            };
            let token = parse_line_token(&line);
            if token.head.is_empty() && token.tail.is_none() {
                continue;
            }
            file.pending_tail = token.tail;
            return Some(token.head);
        }
    }
    pub(super) fn file_readline_raw_impl(&mut self, handle: u32) -> Option<Vec<u8>> {
        let file = self.text_files.get_mut(&handle)?;
        if file.cursor == WRITE_HANDLE_CURSOR {
            return None;
        }
        loop {
            let line = match file.pending_tail.take() {
                Some(tail) => tail,
                None => read_next_line(&file.data, &mut file.cursor)?,
            };
            let line = parse_raw_line(&line);
            if !line.is_empty() {
                return Some(line);
            }
        }
    }
    pub(super) fn file_write_open_impl(&mut self, name: &[u8]) -> u32 {
        let Some(key) = script_output_name(name) else {
            eprintln!(
                "[FILE] rejected script output path {:?}",
                sjis_to_string(name)
            );
            return 0;
        };
        if let Err(error) = self.storage.write(&key, b"") {
            eprintln!("[FILE] failed to open script output {:?}: {}", key, error);
            return 0;
        }
        let handle = self.alloc_handle();
        self.text_files.insert(
            handle,
            TextFile {
                data: Vec::new(),
                cursor: WRITE_HANDLE_CURSOR,
                pending_tail: Some(key.as_bytes().to_vec()),
            },
        );
        eprintln!("[FILE] opened script output {:?} → handle {}", key, handle);
        handle
    }
    pub(super) fn file_puts_impl(&mut self, handle: u32, text: &[u8]) -> i32 {
        let Some(file) = self.text_files.get_mut(&handle) else {
            eprintln!("[FILE] file_puts rejected: invalid handle {}", handle);
            return -1;
        };
        if file.cursor != WRITE_HANDLE_CURSOR {
            eprintln!("[FILE] file_puts rejected: handle {} is not writable", handle);
            return -1;
        }
        let Some(key) = file.pending_tail.as_ref() else {
            return -1;
        };
        let key = String::from_utf8_lossy(key).into_owned();
        let payload = text.split(|byte| *byte == 0).next().unwrap_or(text);
        if file
            .data
            .len()
            .saturating_add(payload.len())
            .saturating_add(1)
            > SCRIPT_OUTPUT_LIMIT
        {
            eprintln!("[FILE] file_puts rejected: output exceeds limit ({})", key);
            return -1;
        }
        let previous_len = file.data.len();
        file.data.extend_from_slice(payload);
        file.data.push(b'\n');
        if let Err(error) = self.storage.write(&key, &file.data) {
            file.data.truncate(previous_len);
            eprintln!("[FILE] failed to write script output {:?}: {}", key, error);
            return -1;
        }
        handle as i32
    }
    pub(super) fn file_close_impl(&mut self, handle: u32) {
        if self.text_files.remove(&handle).is_some() {
            eprintln!("[FILE] closed handle {}", handle);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{MemoryStore, SaveStore};
    use crate::vfs::Vfs;
    use std::sync::Arc;

    fn test_host(entries: Vec<(&str, Vec<u8>)>) -> (EngineHost, Arc<MemoryStore>) {
        let vfs = Vfs::from_memory(
            entries
                .into_iter()
                .map(|(name, data)| (name.to_string(), data))
                .collect(),
        )
        .expect("memory vfs");
        let mut host = EngineHost::new(vfs);
        let store = Arc::new(MemoryStore::new());
        host.set_save_store(store.clone());
        (host, store)
    }

    #[test]
    fn script_output_open_puts_close_roundtrip() {
        let (mut host, store) = test_host(Vec::new());
        let handle = host.file_write_open_impl(b"test.txt");
        assert_ne!(handle, 0);
        assert_eq!(
            store.read("script-output-test.txt").unwrap().as_deref(),
            Some(&b""[..])
        );
        assert_eq!(host.file_puts_impl(handle, b"hello\x00ignored"), handle as i32);
        assert_eq!(
            store.read("script-output-test.txt").unwrap().as_deref(),
            Some(&b"hello\n"[..])
        );
        assert_eq!(host.file_puts_impl(handle, b"world"), handle as i32);
        assert_eq!(
            store.read("script-output-test.txt").unwrap().as_deref(),
            Some(&b"hello\nworld\n"[..])
        );
        assert_eq!(host.file_readline_impl(handle), None);
        assert_eq!(host.file_readline_raw_impl(handle), None);
        host.file_close_impl(handle);
        assert_eq!(host.file_puts_impl(handle, b"late"), -1);
        assert_eq!(host.file_readline_impl(handle), None);
        let reader = host.file_open_impl(b"test.txt");
        assert_ne!(reader, 0);
        assert_eq!(host.file_readline_impl(reader).as_deref(), Some(&b"hello"[..]));
        assert_eq!(host.file_readline_impl(reader).as_deref(), Some(&b"world"[..]));
        assert_eq!(host.file_readline_impl(reader), None);
        host.file_close_impl(reader);
        let handle = host.file_write_open_impl(b"second.txt");
        assert_ne!(handle, 0);
        assert_eq!(
            store.read("script-output-second.txt").unwrap().as_deref(),
            Some(&b""[..])
        );
    }

    #[test]
    fn script_output_rejects_traversal_and_invalid_names() {
        let (mut host, store) = test_host(Vec::new());
        for name in [
            &b""[..],
            &b"."[..],
            &b".."[..],
            &b"../escape.txt"[..],
            &b"/etc/passwd"[..],
            &b"a/b.txt"[..],
            &b"a\\b.txt"[..],
            &b"C:escape.txt"[..],
            &b"trailing."[..],
            &b"nul\x00inside"[..],
        ] {
            assert_eq!(host.file_write_open_impl(name), 0, "{name:?}");
        }
        assert!(store.names().is_empty());
        let handle = host.file_write_open_impl(b"ok.txt");
        assert_ne!(handle, 0);
        assert_eq!(host.file_write_open_impl(b"../ok.txt"), 0);
        assert_eq!(store.names(), vec!["script-output-ok.txt".to_string()]);
    }

    #[test]
    fn script_output_rejects_read_handles_and_missing_handles() {
        let (mut host, store) = test_host(vec![("config.txt", b"key=value\n".to_vec())]);
        let read_handle = host.file_open_impl(b"config.txt");
        assert_ne!(read_handle, 0);
        assert_eq!(host.file_puts_impl(read_handle, b"nope"), -1);
        assert_eq!(host.file_puts_impl(0, b"nope"), -1);
        assert_eq!(host.file_puts_impl(9999, b"nope"), -1);
        assert!(store.names().is_empty());
        assert_eq!(host.file_readline_impl(read_handle).as_deref(), Some(&b"key=value"[..]));
        host.file_close_impl(read_handle);
        assert_eq!(host.file_readline_impl(read_handle), None);
    }

    #[test]
    fn script_output_writes_through_fs_store_temp_dir() {
        let vfs = Vfs::from_memory(Vec::new()).expect("memory vfs");
        let mut host = EngineHost::new(vfs);
        let dir = std::env::temp_dir().join(format!(
            "remajiro-script-output-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        host.set_save_dir(dir.clone());
        let handle = host.file_write_open_impl(b"log.txt");
        assert_ne!(handle, 0);
        assert_eq!(host.file_puts_impl(handle, b"line"), handle as i32);
        host.file_close_impl(handle);
        let written = std::fs::read(dir.join("script-output-log.txt")).unwrap();
        assert_eq!(written, b"line\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
