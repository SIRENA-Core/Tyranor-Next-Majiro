//! Release-mode micro-benchmark report consumed by `tools/perf_baseline.py`.
//!
//! Run directly with:
//! `cargo test --release -p vm --test perf_baseline -- --ignored --nocapture`
//! Each metric prints one parseable line:
//! `PERF name=<metric> ns_per_iter=<int> iters=<int>`

use formats::crypto::crc32;
use formats::save::{
    read_sav_with_layout, write_sav_with_layout, SavFile, SavHeader, SavLayout, ScriptStateEntry,
    SerValue,
};
use formats::script::MjoFile;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;
use vm::ir::{
    from_text, to_mjo_bytes, to_text, validate_script_layout, Args, IrItem, IrModule, IrVersion,
    Target,
};
use vm::opcode::{instruction_size, lookup_inner_opcode, outer_opcode_name};
use vm::strings::{
    char_units, compare, decode_native, encode_native, fold_bytes, normalize_for_native,
};

const SJIS_TEST: &[u8] = b"\x83\x65\x83\x58\x83\x67"; // "テスト"
const MIXED_TEXT: &str = "テスト译文ABC";

fn mixed_bytes() -> Vec<u8> {
    let mut bytes = SJIS_TEST.to_vec();
    bytes.extend_from_slice("译文".as_bytes());
    bytes.extend_from_slice(b"ABC");
    bytes
}

fn native_bytes() -> Vec<u8> {
    let mut bytes = SJIS_TEST.to_vec();
    bytes.extend_from_slice(b"ABC");
    bytes
}

fn measure(name: &str, iters: u32, mut body: impl FnMut()) {
    for _ in 0..(iters / 10).clamp(1, 100) {
        body();
    }
    let started = Instant::now();
    for _ in 0..iters {
        body();
    }
    let nanos = started.elapsed().as_nanos() as u64;
    let per_iter = (nanos + u64::from(iters) / 2) / u64::from(iters);
    println!("PERF name={name} ns_per_iter={per_iter} iters={iters}");
}

fn synthetic_module() -> IrModule {
    let mut body = Vec::with_capacity(202);
    body.push(IrItem::Label("entry".to_string()));
    for value in 0..200i32 {
        body.push(IrItem::Insn {
            opcode: 0x800,
            args: Args::Int(value),
        });
    }
    body.push(IrItem::Insn {
        opcode: 0x82B,
        args: Args::None,
    });
    IrModule {
        version: IrVersion::V1,
        encrypted: false,
        line_count: 1,
        main: Some(Target::Label("entry".to_string())),
        entries: vec![(0x1234_5678, Target::Label("entry".to_string()))],
        body,
    }
}

fn synthetic_save() -> SavFile {
    let layout = &SavLayout::OWARUSEKAI;
    let mut header = SavHeader::new(layout);
    header.description[..7].copy_from_slice(b"PERF   ");
    let mut entry = ScriptStateEntry::default();
    entry.name[..10].copy_from_slice(b"START.MJO\0");
    SavFile {
        header,
        thumbnail: None,
        script_state: vec![entry],
        global_slot_heads: vec![0x11, 0x22],
        thread_slot_heads: Vec::new(),
        local_slot_heads: Vec::new(),
        globals: vec![
            SerValue::Int(7),
            SerValue::String(Arc::from(&b"hello"[..])),
        ],
        thread_globals: Vec::new(),
        locals: Vec::new(),
    }
}

#[test]
#[ignore = "manual perf baseline; run through tools/perf_baseline.py"]
fn perf_baseline_report() {
    let mixed = mixed_bytes();
    let native = native_bytes();
    let utf8_test = "テスト".as_bytes().to_vec();
    let crc_buf: Vec<u8> = (0..64 * 1024).map(|i| (i * 31 + 7) as u8).collect();
    let module = synthetic_module();
    let ir_text = to_text(&module);
    let ir_bytes = to_mjo_bytes(&module).expect("synthetic module assembles");
    let mjo = MjoFile::parse(&ir_bytes).expect("synthetic MJO parses");
    let layout_entries = vec![(0x1234_5678u32, 0u32)];
    let save_layout = SavLayout::OWARUSEKAI;
    let mut save = synthetic_save();

    measure("strings_compare_mixed", 50_000, || {
        black_box(compare(black_box(&mixed), black_box(&utf8_test), false));
    });
    measure("strings_fold_bytes_mixed", 20_000, || {
        black_box(fold_bytes(black_box(&mixed)));
    });
    measure("strings_encode_native_mixed", 20_000, || {
        black_box(encode_native(black_box(MIXED_TEXT)));
    });
    measure("strings_decode_native_sjis", 20_000, || {
        black_box(decode_native(black_box(&native)));
    });
    measure("strings_normalize_for_native_mixed", 20_000, || {
        black_box(normalize_for_native(black_box(&mixed)));
    });
    measure("strings_char_units_mixed", 20_000, || {
        black_box(char_units(black_box(&mixed)));
    });
    measure("crypto_crc32_64k", 200, || {
        black_box(crc32(black_box(&crc_buf)));
    });
    measure("opcode_inner_lookup", 200_000, || {
        black_box(lookup_inner_opcode(black_box(0xB0C8_F550)));
    });
    measure("opcode_outer_name", 200_000, || {
        black_box(outer_opcode_name(black_box(0x308)));
    });
    measure("opcode_instruction_size", 200_000, || {
        black_box(instruction_size(black_box(&mjo.data), 0));
    });
    measure("mjo_parse", 2_000, || {
        black_box(MjoFile::parse(black_box(&ir_bytes)).expect("fixture parses"));
    });
    measure("script_validate_layout", 2_000, || {
        let _ = black_box(validate_script_layout(
            black_box(&mjo.data),
            mjo.main_offset,
            &layout_entries,
        ));
    });
    measure("ir_to_text_200", 2_000, || {
        black_box(to_text(black_box(&module)));
    });
    measure("ir_to_mjo_bytes_200", 2_000, || {
        black_box(to_mjo_bytes(black_box(&module)).expect("fixture assembles"));
    });
    measure("ir_from_text_200", 2_000, || {
        black_box(from_text(black_box(&ir_text)).expect("fixture parses"));
    });
    measure("ir_from_mjo_200", 2_000, || {
        black_box(IrModule::from_mjo(black_box(&mjo)));
    });
    measure("save_write_read_roundtrip", 300, || {
        let bytes = write_sav_with_layout(black_box(&mut save), &save_layout).expect("write");
        black_box(read_sav_with_layout(black_box(&bytes), &save_layout).expect("read"));
    });
}
