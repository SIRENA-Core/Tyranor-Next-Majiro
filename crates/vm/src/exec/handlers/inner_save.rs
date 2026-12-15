use crate::host::Host;
use crate::value::Value;
use super::helpers::InnerArgs;
use super::inner::InnerOutcome;
pub(super) const HASHES: &[u32] = &[
    0x89018DD1, 0x3A3CA0F1, 0x490D6B50, 0x3474D65B, 0x78A6A112,
    0x168EFCB7, 0x65075141, 0xA549E852, 0x4C99B0EA, 0x9143DC9E,
    0xE91B0504, 0x89CE8C53, 0x3378635D, 0x7C3B36C5, 0x1BB47604,
    0x44B5C4ED, 0xF8004993,
];
impl crate::exec::Vm {
    pub(super) fn handle_inner_save<H: Host>(
        &mut self,
        hash: u32,
        count: usize,
        _has_retval: bool,
        host: &mut H,
        args: &[Value],
    ) -> Option<Result<InnerOutcome, crate::exec::VmError>> {
        let args = InnerArgs::new(args, count);
        match hash {
            0x89018DD1 => {
                let slot = args.int_or(0, 0);
                let ok = if let Some(save) = self.pending_save_snapshot.as_ref() {
                    let system = self.snapshot_system_file();
                    host.save_write_slot(slot as i64, save, &system)
                } else {
                    eprintln!(
                        "[SAVE] write slot={} rejected: no resource_load snapshot", slot
                    );
                    false
                };
                if ok {
                    let readmarks = self.snapshot_readmarks();
                    let readmarks_ok = host.save_write_readmarks(&readmarks);
                    if readmarks_ok {
                        eprintln!(
                            "[SAVE] slot={} readmarks persisted ({} records)", slot,
                            readmarks.len()
                        );
                    } else {
                        eprintln!(
                            "[SAVE] slot={} written but readmarks persist failed ({} records)",
                            slot, readmarks.len()
                        );
                    }
                }
                eprintln!("[SAVE] write slot={} ok={}", slot, ok);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3A3CA0F1 => {
                let slot = args.int_or(0, 0);
                let loaded = host.save_read_slot(slot as i64);
                let ok = loaded.is_some();
                if let Some(save) = loaded {
                    self.queue_save_restore(save);
                }
                eprintln!("[SAVE] read slot={} ok={}", slot, ok);
                self.stack.push(Value::int(if ok { 0 } else { -1 }));
                Some(Ok(InnerOutcome::Normal))
            }
            0x490D6B50 => {
                let dst = args.int_or(0, 0) as i64;
                let src = args.int_or(1, 0) as i64;
                host.save_copy_slot(src, dst);
                eprintln!("[SAVE] copy slot {} -> {}", src, dst);
                self.stack.push(Value::int(-1));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3474D65B => {
                let slot = args.int_or(0, 0) as i64;
                let title = args.bytes_or_empty(1);
                host.save_write_title(slot, title);
                eprintln!(
                    "[SAVE] write_title slot={} {:?}", slot,
                    String::from_utf8_lossy(title)
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x78A6A112 => {
                let slot = args.int_or(0, 0) as i64;
                let page = args.int_or(1, 0) as u32;
                let x = args.int_or(2, 0);
                let y = args.int_or(3, 0);
                let ok = host.save_read_thumbnail(slot, page, x, y);
                eprintln!(
                    "[SAVE] read thumbnail slot={} -> page={} ({},{}) ok={}", slot, page,
                    x, y, ok
                );
                self.stack.push(Value::int(if ok { 0 } else { -1 }));
                Some(Ok(InnerOutcome::Normal))
            }
            0x168EFCB7 => {
                let slot = args.int_or(0, 0) as i64;
                host.save_delete_slot(slot);
                eprintln!("[SAVE] delete slot={}", slot);
                self.stack.push(Value::int(-1));
                Some(Ok(InnerOutcome::Normal))
            }
            0x65075141 => {
                let slot = args.int_or(0, 0) as i64;
                let s = host.save_read_meta(slot);
                eprintln!("[SAVE] read_meta slot={} {:?}", slot, s);
                self.stack.push(Value::string_text(&s));
                Some(Ok(InnerOutcome::Normal))
            }
            0xA549E852 => {
                let slot = args.int_or(0, 0) as i64;
                let s = host.save_get_timestamp(slot);
                eprintln!("[SAVE] get_timestamp slot={} {:?}", slot, s);
                self.stack.push(Value::string_text(&s));
                Some(Ok(InnerOutcome::Normal))
            }
            0x4C99B0EA => {
                let s = host.save_get_description();
                eprintln!("[SAVE] get_description {:?}", s);
                self.stack.push(Value::string_text(&s));
                Some(Ok(InnerOutcome::Normal))
            }
            0x9143DC9E => {
                let w = args.int_or(0, 0) as u32;
                let h = args.int_or(1, 0) as u32;
                let src = if count >= 3 { Some(args.int_or(2, 0) as u32) } else { None };
                host.save_make_thumbnail(w, h, src);
                eprintln!("[SAVE] make_thumbnail_simple {}x{} src={:?}", w, h, src);
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0xE91B0504 => {
                let source = args.int_or(0, 0) as u32;
                let sx = args.int_or(1, 0);
                let sy = args.int_or(2, 0);
                let w = args.int_or(3, 0);
                let h = args.int_or(4, 0);
                let dest = args.int_or(5, 0) as u32;
                let dx = args.int_or(6, 0);
                let dy = args.int_or(7, 0);
                let dw = args.int_or(8, 0);
                let dh = args.int_or(9, 0);
                host.save_make_thumbnail_rect(
                    source, sx, sy, w, h, dest, dx, dy, dw, dh,
                );
                eprintln!(
                    "[SAVE] make_thumbnail src={} ({},{}) {}x{} -> dst={} ({},{}) {}x{}",
                    source, sx, sy, w, h, dest, dx, dy, dw, dh
                );
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x89CE8C53 => {
                let page = args.int_or(0, 0) as u32;
                let x = args.int_or(1, 0);
                let y = args.int_or(2, 0);
                let ok = host.save_blit_thumbnail(page, x, y);
                eprintln!(
                    "[SAVE] blit_thumbnail -> page={} ({},{}) ok={}", page, x, y, ok
                );
                self.stack.push(Value::int(if ok { 0 } else { -1 }));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3378635D => {
                self.free_save_snapshot();
                host.save_free_data();
                eprintln!("[SAVE] free_data");
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x7C3B36C5 => {
                let flag = host.save_take_ready_flag();
                eprintln!("[SAVE] get_ready_flag -> {}", flag);
                self.stack.push(Value::int(flag));
                Some(Ok(InnerOutcome::Normal))
            }
            0x1BB47604 => {
                host.save_mark_ready();
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            0x44B5C4ED => {
                let old = host.save_begin_serialize();
                eprintln!("[SAVE] serialize (was_avail={})", old);
                self.stack.push(Value::int(old));
                Some(Ok(InnerOutcome::Normal))
            }
            0xF8004993 => {
                if count >= 1 {
                    if let Some(desc) = args.bytes(0) {
                        let desc = host.localize_save_description(desc);
                        self.set_save_description(&desc);
                        host.save_set_description(&desc);
                        eprintln!(
                            "[SAVE] resource_load desc={:?}", String::from_utf8_lossy(&
                            desc)
                        );
                    }
                }
                if host.save_snapshot_allowed() {
                    self.capture_save_snapshot();
                    if let Some(snapshot) = self.pending_save_snapshot.as_mut() {
                        let audio_blob = host.save_capture_audio_state();
                        if matches!(audio_blob.len(), 0x2E0 | 0x6F0) {
                            snapshot.header.audio_blob = audio_blob;
                        } else {
                            eprintln!(
                                "[SAVE] audio snapshot rejected: expected 0x2E0 or 0x6F0 bytes, got {}",
                                audio_blob.len()
                            );
                        }
                    }
                }
                self.stack.push(Value::int(0));
                Some(Ok(InnerOutcome::Normal))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Host;
    use formats::save::{ReadmarkRecord, SavLayout};

    struct SaveHost {
        audio_blob: Vec<u8>,
        slot_ok: bool,
        readmarks_ok: bool,
        write_slots: Vec<i64>,
        readmarks_calls: Vec<Vec<ReadmarkRecord>>,
        thumbnails: Vec<(u32, i32, i32, i32, i32, u32, i32, i32, i32, i32)>,
    }
    impl SaveHost {
        fn new(audio_blob: Vec<u8>) -> Self {
            Self {
                audio_blob,
                slot_ok: true,
                readmarks_ok: true,
                write_slots: Vec::new(),
                readmarks_calls: Vec::new(),
                thumbnails: Vec::new(),
            }
        }
    }
    impl Host for SaveHost {
        fn save_capture_audio_state(&mut self) -> Vec<u8> {
            self.audio_blob.clone()
        }
        fn save_write_slot(
            &mut self,
            slot: i64,
            _save: &formats::save::SavFile,
            _system: &formats::save::MssFile,
        ) -> bool {
            self.write_slots.push(slot);
            self.slot_ok
        }
        fn save_write_readmarks(&mut self, records: &[ReadmarkRecord]) -> bool {
            self.readmarks_calls.push(records.to_vec());
            self.readmarks_ok
        }
        #[allow(clippy::too_many_arguments)]
        fn save_make_thumbnail_rect(
            &mut self,
            source_page: u32,
            sx: i32,
            sy: i32,
            w: i32,
            h: i32,
            dest_page: u32,
            dx: i32,
            dy: i32,
            dw: i32,
            dh: i32,
        ) {
            self.thumbnails.push((
                source_page, sx, sy, w, h, dest_page, dx, dy, dw, dh,
            ));
        }
    }

    fn vm_with_root_frame() -> crate::exec::Vm {
        let mut vm = crate::exec::Vm::new();
        let script = vm.load_script(vec![0x2B, 0x08]);
        vm.push_frame(script, 0, "save-test").unwrap();
        vm
    }

    fn readmark_name(name: &[u8]) -> [u8; 128] {
        let mut raw = [0u8; 128];
        raw[..name.len()].copy_from_slice(name);
        raw
    }

    #[test]
    fn resource_load_accepts_both_audio_blob_lengths() {
        for (len, layout, expected_len) in [
            (0x2E0usize, SavLayout::V102, 0x2E0usize),
            (0x6F0usize, SavLayout::OWARUSEKAI, 0x6F0usize),
        ] {
            let mut vm = vm_with_root_frame();
            let blob: Vec<u8> = (0..len).map(|index| (index * 7 + 3) as u8).collect();
            let mut host = SaveHost::new(blob.clone());
            let outcome = vm
                .handle_inner_save(0xF8004993, 0, false, &mut host, &[])
                .expect("resource_load handled")
                .expect("resource_load succeeds");
            assert!(matches!(outcome, InnerOutcome::Normal));
            let snapshot = vm.pending_save_snapshot.as_ref().expect("snapshot captured");
            assert_eq!(snapshot.header.audio_blob.len(), expected_len);
            assert_eq!(snapshot.header.audio_blob, blob);
            let mut save = snapshot.clone();
            let bytes = formats::save::write_sav_with_layout(&mut save, &layout)
                .expect("layout serialize");
            let parsed = formats::save::read_sav_with_layout(&bytes, &layout)
                .expect("layout parse");
            assert_eq!(parsed.header.audio_blob, blob);
        }
    }

    #[test]
    fn resource_load_rejects_unknown_audio_blob_length() {
        let mut vm = vm_with_root_frame();
        let mut host = SaveHost::new(vec![0x5A; 0x123]);
        vm.handle_inner_save(0xF8004993, 0, false, &mut host, &[])
            .expect("handled")
            .expect("ok");
        let snapshot = vm.pending_save_snapshot.as_ref().expect("snapshot");
        assert_eq!(snapshot.header.audio_blob.len(), formats::save::AUDIO_BLOB_SIZE);
        assert!(snapshot.header.audio_blob.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn do_save_persists_readmarks_after_slot_write() {
        let mut vm = vm_with_root_frame();
        vm.restore_readmarks(vec![ReadmarkRecord {
            name: readmark_name(b"start.mjo"),
            bit_count: 5,
            data: vec![0; 17],
        }]);
        vm.capture_save_snapshot();
        let expected_readmarks = vm.snapshot_readmarks();
        let mut host = SaveHost::new(vec![0; formats::save::AUDIO_BLOB_SIZE]);
        let outcome = vm
            .handle_inner_save(0x89018DD1, 1, false, &mut host, &[Value::int(4)])
            .expect("do_save handled")
            .expect("do_save succeeds");
        assert!(matches!(outcome, InnerOutcome::Normal));
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
        assert_eq!(host.write_slots, vec![4]);
        assert_eq!(host.readmarks_calls, vec![expected_readmarks]);

        // Slot write failure must not publish readmarks; return value stays 0.
        vm.stack.truncate(0);
        let mut failed = SaveHost::new(Vec::new());
        failed.slot_ok = false;
        vm.handle_inner_save(0x89018DD1, 1, false, &mut failed, &[Value::int(5)])
            .expect("handled")
            .expect("ok");
        assert_eq!(failed.write_slots, vec![5]);
        assert!(failed.readmarks_calls.is_empty());
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));

        // Readmark failure is logged but does not change the syscall result.
        vm.stack.truncate(0);
        let mut readmark_failed = SaveHost::new(Vec::new());
        readmark_failed.readmarks_ok = false;
        vm.handle_inner_save(0x89018DD1, 1, false, &mut readmark_failed, &[Value::int(6)])
            .expect("handled")
            .expect("ok");
        assert_eq!(readmark_failed.readmarks_calls.len(), 1);
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
    }

    #[test]
    fn make_thumbnail_route_sends_ten_rectangle_arguments() {
        let mut vm = vm_with_root_frame();
        let mut host = SaveHost::new(vec![0; formats::save::AUDIO_BLOB_SIZE]);
        let args = vec![
            Value::int(64),
            Value::int(32),
            Value::int(3),
            Value::int(2),
            Value::int(16),
            Value::int(8),
            Value::int(2),
            Value::int(1),
            Value::int(4),
            Value::int(5),
        ];
        let outcome = vm
            .handle_inner_save(0xE91B0504, args.len(), false, &mut host, &args)
            .expect("make_thumbnail handled")
            .expect("make_thumbnail succeeds");
        assert!(matches!(outcome, InnerOutcome::Normal));
        assert_eq!(host.thumbnails, vec![(5, 4, 1, 2, 8, 16, 2, 3, 32, 64)]);
        assert_eq!(vm.stack.peek().and_then(Value::as_int), Some(0));
    }
}

