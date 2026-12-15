//! End-to-end public-API smoke tests: synthetic bytecode and IR-assembled
//! modules executed by `Vm` with the built-in `TraceHost`.

use formats::crypto::crc32;
use formats::script::MjoFile;
use vm::ir::{from_text, to_mjo_bytes, validate_script_layout};
use vm::{LoadedScript, StepResult, TraceHost, Value, Vm, VmError};

const RESULT_KEY: u32 = 0x1122_3344;

fn emit_ldc_i(code: &mut Vec<u8>, value: i32) {
    code.extend_from_slice(&0x800u16.to_le_bytes());
    code.extend_from_slice(&value.to_le_bytes());
}

#[test]
fn raw_bytecode_executes_and_stores_global_result() {
    let mut code = Vec::new();
    emit_ldc_i(&mut code, 21);
    emit_ldc_i(&mut code, 21);
    code.extend_from_slice(&0x118u16.to_le_bytes()); // add.i
    code.extend_from_slice(&0x210u16.to_le_bytes()); // stp.i
    code.extend_from_slice(&0x0000u16.to_le_bytes()); // tag: scope=Global
    code.extend_from_slice(&RESULT_KEY.to_le_bytes());
    code.extend_from_slice(&0x0000u16.to_le_bytes()); // index
    code.extend_from_slice(&0x82Bu16.to_le_bytes()); // ret

    let mut vm = Vm::new();
    let script = vm.load_script(code);
    assert_eq!(script, 0);
    let mut host = TraceHost;
    let result = vm
        .run_entry(script, 0, "tiny-main", &mut host)
        .expect("synthetic script runs");
    assert_eq!(result, StepResult::Returned);
    assert_eq!(vm.frame_depth(), 0);
    assert_eq!(
        vm.system_global_value(RESULT_KEY).and_then(Value::as_int),
        Some(42)
    );
}

#[test]
fn ir_assembled_module_loads_as_loaded_script_and_runs_entries() {
    let text = r#"# majiro-ir 1
@magic v1
@line_count 3
@main :main
@entry 0x0BADF00D :main
@entry 0x12345678 :helper

@label main:
0x000000: 0x801 text "hits" ; ldstr
0x000008: 0x82B ; ret
@label helper:
0x00000A: 0x800 40 ; ldc.i
0x000010: 0x800 2 ; ldc.i
0x000016: 0x118 ; add.i
0x000018: 0x210 imm 0x0000 0x0BADCAFE 0x0000 ; stp.i
0x000022: 0x82B ; ret
"#;
    let module = from_text(text).expect("fixture IR parses");
    let bytes = to_mjo_bytes(&module).expect("fixture assembles");
    let mjo = MjoFile::parse(&bytes).expect("assembled MJO parses");
    let entries: Vec<(u32, u32)> =
        mjo.entries.iter().map(|entry| (entry.name_hash, entry.offset)).collect();
    assert_eq!(validate_script_layout(&mjo.data, mjo.main_offset, &entries), Ok(()));
    assert_eq!(entries, vec![(0x0BAD_F00D, 0), (0x1234_5678, 10)]);

    let loaded = LoadedScript {
        name: "TINY.MJO".to_string(),
        code: mjo.data.clone(),
        code_crc32: crc32(&mjo.data),
        main_offset: mjo.main_offset,
        line_count: mjo.line_count,
        entries,
    };
    let mut vm = Vm::new();
    let script = vm.load_resolved_script(loaded);
    assert_eq!(vm.script_code(script), mjo.data.as_slice());
    assert_eq!(vm.script_entries(script).len(), 2);
    assert_eq!(vm.script_entries(script)[1].name_hash, 0x1234_5678);
    assert_eq!(vm.script_entries(script)[1].offset, 10);

    let mut host = TraceHost;
    let main = vm
        .run_entry(script, mjo.main_offset as usize, "main", &mut host)
        .expect("main entry runs");
    assert_eq!(main, StepResult::Returned);
    assert_eq!(vm.frame_depth(), 0);

    let helper_offset = vm
        .script_entries(script)
        .iter()
        .find(|entry| entry.name_hash == 0x1234_5678)
        .expect("helper entry registered")
        .offset as usize;
    let helper = vm
        .run_entry(script, helper_offset, "helper", &mut host)
        .expect("helper entry runs");
    assert_eq!(helper, StepResult::Returned);
    assert_eq!(
        vm.system_global_value(0x0BAD_CAFE).and_then(Value::as_int),
        Some(42)
    );

    let error = vm
        .run_entry(script, mjo.data.len() + 1, "oob", &mut host)
        .expect_err("entry beyond code length is rejected");
    assert!(
        matches!(&error, VmError::Other(message) if message.contains("beyond code len")),
        "{error:?}"
    );
}
