use super::*;
use std::io::Cursor;

fn put(buf: &mut [u8], i: usize, n: usize) {
    buf[i..i + 4].copy_from_slice(&(n as u32).to_le_bytes());
}
fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
fn string(op: u16, s: &[u8]) -> Vec<u8> {
    [
        op.to_le_bytes().as_slice(),
        &((s.len() + 1) as u16).to_le_bytes(),
        s,
        &[0],
    ]
    .concat()
}
fn node(
    table: &mut Vec<u8>,
    id: u32,
    depth: u32,
    n: u32,
    name: &str,
    file: Option<(&mut Vec<u8>, &[u8])>,
) {
    for v in [id, depth, n] {
        table.extend(v.to_le_bytes())
    }
    table.extend(wide(name));
    table.extend([0, 0]);
    if let Some((data, bytes)) = file {
        let mut m = [0; 58];
        m[0] = 2;
        put(&mut m, 3, bytes.len());
        put(&mut m, 42, data.len());
        put(&mut m, 50, bytes.len());
        table.extend(m);
        data.extend(bytes);
    } else {
        table.push(3);
        table.extend([0; 29]);
    }
}
const SECTION: usize = 0x80 + 24 + 224;
const EVB: usize = 0x400 + 160;
const TABLE: usize = EVB + 64;
fn fixture() -> Vec<u8> {
    let mut dll = vec![0; 128];
    dll[..2].copy_from_slice(b"MZ");
    put(&mut dll, 60, 64);
    dll[64..70].copy_from_slice(b"PE\0\0\x4c\x01");
    dll[87] = 0x20;
    dll.extend([0xc6, 0x40, 0x17, 0x86]);
    dll.extend(wide("SetMJOHook\0\\#mjo\\\0\\#txt\\\0lines cnt error"));
    let mut script = vec![0; 32];
    script[..15].copy_from_slice(b"MajiroObjV1.000");
    let code = string(0x840, b"x");
    put(&mut script, 28, code.len());
    script.extend(code);

    let mut data = vec![];
    let mut t = vec![0; 19];
    t[12] = 1;
    node(&mut t, 1, 1, 3, "%DEFAULT FOLDER%", None);
    node(&mut t, 2, 2, 0, "a.dll", Some((&mut data, &dll)));
    node(&mut t, 3, 2, 1, "#mjo", None);
    node(&mut t, 4, 3, 0, "a.mjo", Some((&mut data, &script)));
    node(&mut t, 5, 2, 1, "#txt", None);
    node(
        &mut t,
        6,
        3,
        0,
        "a.txt",
        Some((&mut data, &wide("\u{feff}y"))),
    );
    let len = t.len() - 4;
    put(&mut t, 0, len);
    t.extend(data);
    let mut b = vec![0; TABLE];
    b[..2].copy_from_slice(b"MZ");
    put(&mut b, 60, 0x80);
    b[0x80..0x84].copy_from_slice(b"PE\0\0");
    b[0x86] = 2;
    b[0x94] = 224;
    b[0x98] = 11;
    b[0x99] = 1;
    b[SECTION..SECTION + 8].copy_from_slice(b".detour\0");
    put(&mut b, SECTION + 12, 0x1000);
    put(&mut b, SECTION + 16, 512);
    put(&mut b, SECTION + 20, 512);
    b[512..520].copy_from_slice(b"\x40\0\0\0Dtr\0");
    put(&mut b, 520, 64);
    put(&mut b, 552, 0x1000);
    put(&mut b, 512 + 64 + 12, 0x1080);
    b[640..645].copy_from_slice(b"a.dll");
    b[SECTION + 40..SECTION + 48].copy_from_slice(b".enigma1");
    put(&mut b, SECTION + 56, 224 + t.len());
    put(&mut b, SECTION + 60, 1024);
    put(&mut b, EVB - 4, 160);
    b[EVB..EVB + 4].copy_from_slice(b"EVB\0");
    for (i, n) in [
        (4, 64),
        (16, 1),
        (20, 3),
        (24, 64),
        (32, t.len()),
        (48, 64 + t.len()),
    ] {
        put(&mut b, EVB + i, n)
    }
    b.extend(t);
    b
}
#[test]
fn lazy_range_and_detect() {
    let b = fixture();
    let package = detect(Cursor::new(&b)).unwrap();
    assert_eq!(package.scripts(), ["a.mjo"]);
    assert_eq!(
        package.script("A.MJO").unwrap().1[0].replacement,
        Replacement::Text(vec!["y".into()])
    );
    let shared = package.container();
    let mut c = shared.lock().unwrap();
    assert_eq!(c.read_at("#TXT/a.txt", 2, 2).unwrap(), b"y\0");
    assert!(c.read_at("#txt/a.txt", 3, 2).is_err());
    assert!(c.read_at("#txt/a.txt", u64::MAX, 1).is_err());
    assert!(c.read_at("a.txt", 0, 1).is_err());
}
#[test]
fn original_and_multiple_candidates() {
    let valid = fixture();
    let mut original = valid.clone();
    original[SECTION + 40] = b'_';
    assert!(Container::open(Cursor::new(&original)).unwrap().is_none());
    let mut no_hook = valid.clone();
    no_hook[640] = b'b';
    assert!(detect(Cursor::new(&no_hook)).is_err());
    let mut misses = Vec::new();
    let (name, _) = select(
        ["z.exe", "a_cn.exe", "p.exe", "b.exe"]
            .map(String::from)
            .to_vec(),
        |name| {
            Ok(Cursor::new(match name {
                "a_cn.exe" => &original,
                "b.exe" => &no_hook,
                _ => &valid,
            }))
        },
        |n, _| misses.push(n.to_string()),
    )
    .unwrap();
    assert_eq!(misses, ["a_cn.exe", "b.exe"]);
    assert_eq!(name, "p.exe");
}
#[test]
fn reject_bad_tables_and_paths() {
    let b = fixture();
    for i in [
        60,
        SECTION + 60,
        EVB - 4,
        EVB + 32,
        TABLE,
        TABLE + 19 + 8,
        512 + 64 + 12,
    ] {
        let mut bad = b.clone();
        put(&mut bad, i, u32::MAX as usize);
        assert!(Container::open(Cursor::new(bad)).is_err(), "{i}");
    }
    let i = b.windows(10).position(|w| w == wide("a.txt")).unwrap();
    for s in ["../ab", "a\\b.c", "c:foo", "abc.."] {
        let mut bad = b.clone();
        bad[i..i + 10].copy_from_slice(&wide(s));
        assert!(Container::open(Cursor::new(bad)).is_err());
    }
    for j in [3, 42, 50] {
        let mut bad = b.clone();
        bad[i + 12 + j] ^= 1;
        assert!(Container::open(Cursor::new(bad)).is_err());
    }
    for n in 0..b.len() {
        assert!(!matches!(
            Container::open(Cursor::new(&b[..n])),
            Ok(Some(_))
        ))
    }
}
#[test]
fn logical_rows_include_push_and_allow_reflow() {
    let mut code = string(0x801, b"ascii");
    code.extend(string(0x801, &[0x81, 0x40]));
    let start = code.len();
    code.extend(string(0x840, b"x"));
    code.extend([0x41, 8, 0x42, 8, 2, 0, b'n', 0, 0x3a, 8, 9, 0]);
    code.extend(string(0x840, b"y"));
    let rows = restore(&code, &wide("\u{feff}x\r\na\\nb\\nc\r\n")).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].replacement, Replacement::Push("x".into()));
    assert_eq!(rows[1].source_count, 2);
    assert_eq!(rows[1].code, start..code.len());
    assert_eq!(
        rows[1].replacement,
        Replacement::Text(vec!["a".into(), "b".into(), "c".into()])
    );
    code[start + 12] = b'p';
    assert!(restore(&code, b"a\r\nb").is_err());
}
#[test]
fn mixed_encoding_and_invalid_input() {
    let mut code = string(0x801, &[0x81, 0x40]);
    code.extend(string(0x840, b"b"));
    let rows = restore(&code, b"\x81\x40\r\n\xa1\xa1\r\n").unwrap();
    assert!(rows[0].unchanged);
    assert_eq!(
        rows[1].replacement,
        Replacement::Text(vec!["\u{3000}".into()])
    );
    for bad in [
        b"one".as_slice(),
        b"x\r\ny\r\nz",
        b"x\\ny\r\nz",
        b"x\r\n\xff",
        b"\xff\xfe\x01",
    ] {
        assert!(restore(&code, bad).is_err());
    }
    assert!(restore(&code[..code.len() - 1], b"x\r\ny").is_err());
    assert!(restore(&[0xff, 0xff], b"x").is_err());
}

#[test]
fn refuse_missing_features_and_bad_translation() {
    let b = fixture();
    for key in [
        wide("SetMJOHook"),
        wide("#txt"),
        vec![0xc6, 0x40, 0x17, 0x86],
        wide("\u{feff}y"),
    ] {
        let mut bad = b.clone();
        let i = b.windows(key.len()).position(|s| s == key).unwrap();
        if key == wide("\u{feff}y") {
            bad[i + 3] = 0xd8; // 孤立的 UTF-16 高代理项
        } else {
            bad[i] ^= 1;
        }
        assert!(detect(Cursor::new(bad)).is_err());
    }
}

#[test]
fn nested_reader_rejects_cross_file_reads() {
    use formats::remote::RemoteReader;
    let c = Container::open(Cursor::new(fixture())).unwrap().unwrap();
    let shared = std::sync::Mutex::new(c);
    let len = shared.size_of("a.dll").unwrap();
    assert!(shared.read_at("a.dll", len - 1, 2).is_err());
    assert_eq!(shared.read_at("a.dll", 0, 2).unwrap(), b"MZ");
}

#[test]
fn empty_rows_keep_their_positions() {
    let code = string(0x840, b"a").repeat(3);
    let rows = restore(&code, &wide("\u{feff}x\r\n\r\ny")).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].replacement, Replacement::Text(vec![String::new()]));
    assert_eq!(rows[2].code, 12..18);
}
