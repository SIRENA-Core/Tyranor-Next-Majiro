//! Public-API round-trip coverage for the IR text / MJO bytecode layer.
//!
//! Complements the in-module unit tests with end-to-end pipelines:
//! text -> module -> MJO bytes -> `MjoFile::parse` -> module -> text -> bytes.

use formats::script::{MjoFile, NO_MAIN_OFFSET};
use vm::ir::{
    check_module, from_text, to_mjo_bytes, to_text, validate_script_layout, Args, IrItem,
    IrModule, IrVersion, StrPayload, Target,
};

const V1_TEXT: &str = r#"# majiro-ir 1
@magic v1
@line_count 9
@main @0xFFFFFFFF
@entry 0x12345678 :start

@label start:
0x000000: 0x801 text "表示" ; ldstr
@tr from "表示" -> "Display"
0x000008: 0x841 ; proc
@tr "proc line"
0x00000A: 0x800 41 ; ldc.i
0x000010: 0x308 imm 0x0800 0x11223344 0x0001 ; stelemp.shr
0x00001A: 0x310 imm 0x0800 0x11223344 0x0002 ; stelemp.and
0x000024: 0x318 imm 0x0800 0x11223344 0x0003 ; stelemp.xor
0x00002E: 0x320 imm 0x0800 0x11223344 0x0004 ; stelemp.or
0x000038: 0x82B ; ret
"#;

fn assert_module_eq(left: &IrModule, right: &IrModule) {
    assert_eq!(left.version, right.version);
    assert_eq!(left.encrypted, right.encrypted);
    assert_eq!(left.line_count, right.line_count);
    assert_eq!(left.main, right.main);
    assert_eq!(left.entries, right.entries);
    assert_eq!(left.body, right.body);
}

#[test]
fn v1_text_module_round_trips_bytes_and_translations() {
    let module = from_text(V1_TEXT).expect("v1 text parses");
    assert_eq!(module.version, IrVersion::V1);
    assert!(!module.encrypted);
    assert_eq!(module.line_count, 9);
    assert_eq!(module.main, None);
    assert_eq!(module.entries, vec![(0x1234_5678, Target::Label("start".into()))]);

    assert_eq!(module.body[0], IrItem::Label("start".into()));
    assert_eq!(
        module.body[1],
        IrItem::Insn {
            opcode: 0x801,
            args: Args::Str(StrPayload::Text("表示".into())),
        }
    );
    assert_eq!(
        module.body[2],
        IrItem::Tr {
            source: Some("表示".into()),
            text: "Display".into(),
        }
    );
    assert_eq!(
        module.body[3],
        IrItem::Insn {
            opcode: 0x841,
            args: Args::None,
        }
    );
    assert_eq!(
        module.body[4],
        IrItem::Tr {
            source: None,
            text: "proc line".into(),
        }
    );
    for (index, opcode) in [0x308u16, 0x310, 0x318, 0x320].into_iter().enumerate() {
        let Some(IrItem::Insn { opcode: seen, args }) = module.body.get(6 + index) else {
            panic!("body[{index}] should be an immediate store instruction");
        };
        assert_eq!(*seen, opcode);
        assert_eq!(
            *args,
            Args::Imm {
                tag: 0x0800,
                imm: 0x1122_3344,
                flag: index as u16 + 1,
            }
        );
    }

    assert_eq!(
        module.text_translations(),
        vec![(0x8, None, "proc line".to_string())]
    );
    assert_eq!(
        module.display_translations(),
        vec![(
            Some("表示".to_string()),
            Some("表示".to_string()),
            "Display".to_string(),
        )]
    );
    let (errors, notes) = check_module(&module);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(notes[0].contains("version=1"), "{notes:?}");
    assert!(notes[0].contains("identity_expected=true"), "{notes:?}");
    assert!(notes[0].contains("@tr=2"), "{notes:?}");
    assert!(notes[0].contains("utf8 payloads=0"), "{notes:?}");

    // text -> module -> text -> module is lossless (translations and labels kept).
    let text = to_text(&module);
    assert!(text.contains("@main @0xFFFFFFFF"), "{text}");
    assert!(text.contains("@tr from \"表示\" -> \"Display\""), "{text}");
    assert!(text.contains("@tr \"proc line\""), "{text}");
    let reparsed = from_text(&text).expect("emitted text parses");
    assert_module_eq(&module, &reparsed);

    // module -> MJO bytes -> MjoFile -> module -> text -> bytes is byte-stable.
    let bytes = to_mjo_bytes(&module).expect("assembly succeeds");
    assert_eq!(&bytes[0x10..0x14], &NO_MAIN_OFFSET.to_le_bytes());
    let mjo = MjoFile::parse(&bytes).expect("assembled bytes parse as MJO");
    assert!(!mjo.has_main());
    assert_eq!(mjo.main_offset, NO_MAIN_OFFSET);
    assert_eq!(mjo.line_count, 9);
    assert_eq!(mjo.entries.len(), 1);
    assert_eq!(mjo.entries[0].name_hash, 0x1234_5678);
    assert_eq!(mjo.entries[0].offset, 0);
    assert_eq!(mjo.data.len(), 0x3A);
    let layout_entries: Vec<(u32, u32)> =
        mjo.entries.iter().map(|entry| (entry.name_hash, entry.offset)).collect();
    assert_eq!(validate_script_layout(&mjo.data, mjo.main_offset, &layout_entries), Ok(()));

    let decoded = IrModule::from_mjo(&mjo);
    assert_eq!(decoded.version, IrVersion::V1);
    assert!(decoded.main.is_none());
    assert_eq!(decoded.entries.len(), 1);
    let reencoded = to_mjo_bytes(&decoded).expect("re-encode");
    assert_eq!(reencoded, bytes);
    let from_text_again =
        to_mjo_bytes(&from_text(&to_text(&decoded)).expect("canonical text parses")).unwrap();
    assert_eq!(from_text_again, bytes);

    // @tr annotations are diagnostics and never change emitted bytecode.
    let mut without_tr = IrModule {
        version: module.version,
        encrypted: module.encrypted,
        line_count: module.line_count,
        main: module.main.clone(),
        entries: module.entries.clone(),
        body: module
            .body
            .iter()
            .filter(|item| !matches!(item, IrItem::Tr { .. }))
            .cloned()
            .collect(),
    };
    assert_eq!(to_mjo_bytes(&without_tr).unwrap(), bytes);
    without_tr.body.clear();
    without_tr.entries.clear();
    assert_eq!(to_mjo_bytes(&without_tr).unwrap().len(), 0x1C + 4);
}

#[test]
fn encrypted_x1_module_round_trips() {
    let text = r#"# majiro-ir 1
@magic x1
@line_count 2
@main :entry
@entry 0x00000001 :entry

@label entry:
0x000000: 0x800 7 ; ldc.i
0x000006: 0x82B ; ret
"#;
    let module = from_text(text).expect("encrypted IR parses");
    assert!(module.encrypted);
    assert_eq!(module.main, Some(Target::Label("entry".into())));
    let bytes = to_mjo_bytes(&module).expect("assemble encrypted module");
    assert!(bytes.starts_with(b"MajiroObjX1.000\0"));
    let plain = {
        let mut plain = module.clone();
        plain.encrypted = false;
        to_mjo_bytes(&plain).unwrap()
    };
    assert_ne!(plain, bytes, "x1 payload must be encrypted on disk");

    let mjo = MjoFile::parse(&bytes).expect("x1 archive parses");
    assert!(mjo.encrypted);
    assert_eq!(mjo.magic, "MajiroObjX1.000");
    assert_eq!(mjo.data, vec![0x00, 0x08, 0x07, 0, 0, 0, 0x2B, 0x08]);
    assert_eq!(mjo.main_offset, 0);
    assert_eq!(validate_script_layout(&mjo.data, mjo.main_offset, &[(1, 0)]), Ok(()));

    let decoded = IrModule::from_mjo(&mjo);
    assert!(decoded.encrypted);
    let insns: Vec<&IrItem> = decoded
        .body
        .iter()
        .filter(|item| matches!(item, IrItem::Insn { .. }))
        .collect();
    assert_eq!(insns.len(), 2, "{:?}", decoded.body);
    assert_eq!(to_mjo_bytes(&decoded).unwrap(), bytes);
    let canonical = from_text(&to_text(&decoded)).unwrap();
    assert!(canonical.encrypted);
    assert_eq!(to_mjo_bytes(&canonical).unwrap(), bytes);
}

#[test]
fn v2_symbolic_control_flow_and_utf8_payload_round_trip() {
    let text = r#"# majiro-ir 2
@magic v1
@line_count 4
@main :main
@entry 0x0A0B0C0D :main

@label main:
0x000000: 0x801 utf8 "译文" ; ldstr
@tr from "原文" -> "译文"
0x00000A: 0x82D :done ; brtrue
0x000010: 0x801 text "abc" ; ldstr
0x000017: 0x82C :done ; br
@label done:
0x00001D: 0x82B ; ret
"#;
    let module = from_text(text).expect("v2 IR parses");
    assert_eq!(module.version, IrVersion::V2);
    assert_eq!(module.main, Some(Target::Label("main".into())));
    assert_eq!(module.body[0], IrItem::Label("main".into()));
    assert_eq!(
        module.body[1],
        IrItem::Insn {
            opcode: 0x801,
            args: Args::Str(StrPayload::Utf8("译文".as_bytes().to_vec())),
        }
    );
    assert_eq!(
        module.body[2],
        IrItem::Tr {
            source: Some("原文".into()),
            text: "译文".into(),
        }
    );
    assert!(module.body.contains(&IrItem::Insn {
        opcode: 0x82D,
        args: Args::RelT(Target::Label("done".into())),
    }));
    assert!(module.body.contains(&IrItem::Insn {
        opcode: 0x82C,
        args: Args::RelT(Target::Label("done".into())),
    }));

    let (errors, notes) = check_module(&module);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(notes[0].contains("version=2"), "{notes:?}");
    assert!(notes[0].contains("identity_expected=false"), "{notes:?}");
    assert!(notes[0].contains("@tr=1"), "{notes:?}");
    assert!(notes[0].contains("escapes=0"), "{notes:?}");
    assert!(notes[0].contains("utf8 payloads=1"), "{notes:?}");

    let rendered = to_text(&module);
    assert!(rendered.contains("utf8 \"译文\""), "{rendered}");
    assert!(rendered.contains("@label done:"), "{rendered}");
    assert!(rendered.contains(":done"), "{rendered}");
    assert_module_eq(&module, &from_text(&rendered).expect("v2 text reparses"));

    let bytes = to_mjo_bytes(&module).expect("assemble v2 module");
    let mjo = MjoFile::parse(&bytes).expect("v2 bytes parse");
    assert_eq!(mjo.main_offset, 0);
    assert_eq!(mjo.data.len(), 0x1F);
    assert_eq!(mjo.entries[0].offset, 0);
    assert_eq!(
        validate_script_layout(&mjo.data, mjo.main_offset, &[(0x0A0B_0C0D, 0)]),
        Ok(())
    );

    let decoded = IrModule::from_mjo_v2(&mjo);
    assert_eq!(decoded.version, IrVersion::V2);
    assert!(matches!(decoded.main, Some(Target::Label(_))));
    // The UTF-8 bytes are not SJIS-round-trippable text, so they stay byte-exact.
    assert_eq!(to_mjo_bytes(&decoded).unwrap(), bytes);
    let reencoded =
        to_mjo_bytes(&from_text(&to_text(&decoded)).expect("decoded v2 text parses")).unwrap();
    assert_eq!(reencoded, bytes);
}

#[test]
fn check_module_reports_escapes_and_rejects_mid_instruction_targets() {
    let bad = from_text(
        r#"# majiro-ir 2
@magic v1
@line_count 1
@main @0x000001
@entry 0x11111111 @0x000000
0x000000: 0x800 1 ; ldc.i
0x000006: 0x82C @0x000001 ; br
0x00000C: 0x82B ; ret
"#,
    )
    .expect("text with absolute targets parses");
    let (errors, notes) = check_module(&bad);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("jump @0x000001 lands mid-instruction"),
        "{errors:?}"
    );
    assert!(notes[0].contains("escapes=1"), "{notes:?}");
    let bytes = to_mjo_bytes(&bad).expect("assembly does not re-validate layouts");
    let mjo = MjoFile::parse(&bytes).expect("main offset is still within code bounds");
    assert_eq!(mjo.main_offset, 1);
    let layout = validate_script_layout(
        &mjo.data,
        mjo.main_offset,
        &mjo.entries.iter().map(|e| (e.name_hash, e.offset)).collect::<Vec<_>>(),
    );
    assert!(
        matches!(&layout, Err(message) if message.contains("main offset 0x1")),
        "{layout:?}"
    );

    let good = from_text(
        r#"# majiro-ir 2
@magic v1
@line_count 1
@main @0x000000
@entry 0x11111111 @0x000000
0x000000: 0x800 1 ; ldc.i
0x000006: 0x82C @0x000006 ; br
0x00000C: 0x82B ; ret
"#,
    )
    .expect("aligned module parses");
    let (errors, notes) = check_module(&good);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(notes[0].contains("escapes=1"), "{notes:?}");
    let bytes = to_mjo_bytes(&good).expect("assemble aligned module");
    let mjo = MjoFile::parse(&bytes).expect("aligned bytes parse");
    let entries: Vec<(u32, u32)> =
        mjo.entries.iter().map(|e| (e.name_hash, e.offset)).collect();
    assert_eq!(validate_script_layout(&mjo.data, mjo.main_offset, &entries), Ok(()));
    // v1 decoding keeps the relative displacement, and the canonical text still
    // re-assembles to the identical byte stream.
    let decoded = IrModule::from_mjo(&mjo);
    assert_eq!(to_mjo_bytes(&decoded).unwrap(), bytes);
    assert_eq!(
        to_mjo_bytes(&from_text(&to_text(&decoded)).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn text_parser_and_assembler_report_actionable_errors() {
    let missing_version = from_text("@magic v1\n@main @0x000000\n").unwrap_err();
    assert!(
        missing_version.contains("missing `# majiro-ir N` version header"),
        "{missing_version}"
    );
    let unknown_version = from_text("# majiro-ir 9\n@magic v1\n").unwrap_err();
    assert!(unknown_version.contains("unknown IR version"), "{unknown_version}");
    let unknown_directive = from_text("# majiro-ir 1\n@magic v1\n@bogus\n").unwrap_err();
    assert!(
        unknown_directive.contains("unknown directive @bogus"),
        "{unknown_directive}"
    );
    let v1_utf8 = from_text("# majiro-ir 1\n@magic v1\n0x000000: 0x801 utf8 \"x\"\n")
        .unwrap_err();
    assert!(v1_utf8.contains("requires `# majiro-ir 2`"), "{v1_utf8}");

    let duplicate = from_text(
        "# majiro-ir 1\n@magic v1\n@label dup:\n0x000000: 0x82B\n@label dup:\n0x000002: 0x82B\n",
    )
    .expect("duplicate labels parse");
    let error = to_mjo_bytes(&duplicate).unwrap_err();
    assert!(error.contains("duplicate label dup"), "{error}");

    let unresolved =
        from_text("# majiro-ir 2\n@magic v1\n@main :ghost\n0x000000: 0x82B\n").unwrap();
    let error = to_mjo_bytes(&unresolved).unwrap_err();
    assert!(error.contains("unresolved label ghost"), "{error}");
}
