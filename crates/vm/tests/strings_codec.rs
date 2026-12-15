//! Public-API coverage for the reversible CP932 / UTF-8 string layer.
//!
//! Exercises the boundary rules that translated scripts rely on: raw VM
//! strings may hold native SJIS bytes and UTF-8 payloads side by side.

use vm::strings::{
    char_count, char_units, compare, compare_with_case, crc32_folded, cstr, decode_native,
    display_text, encode_cp932_exact, encode_native, encode_native_checked, find, fold,
    fold_bytes, fold_with_case, hash_name, native_char, native_code, normalize_for_native,
    parse_atoi_with_mode, slice_units, split_count, split_field, strleft, strmid, strright,
    uppercase_bytes, wildcard_match, NATIVE_ESCAPE_BASE,
};
use vm::{IntegerParse, StringCase, Value};

const SJIS_TEST: &[u8] = b"\x83\x65\x83\x58\x83\x67"; // "テスト"
const SJIS_DISPLAY: &[u8] = b"\x95\x5C\x8E\xA6"; // "表示"

fn sjis_test() -> Vec<u8> {
    SJIS_TEST.to_vec()
}

#[test]
fn value_string_text_follows_reversible_storage_rule() {
    let native = Value::string_text("テスト");
    assert_eq!(native.as_str_bytes(), Some(SJIS_TEST));
    assert_eq!(display_text(native.as_str_bytes().unwrap()), "テスト");
    assert_eq!(encode_cp932_exact("テスト"), Some(SJIS_TEST.to_vec()));

    // Simplified Chinese has no CP932 mapping, so host text falls back to UTF-8.
    assert_eq!(encode_cp932_exact("译文"), None);
    let utf8 = Value::string_text("译文");
    assert_eq!(utf8.as_str_bytes(), Some("译文".as_bytes()));
    assert_eq!(display_text(utf8.as_str_bytes().unwrap()), "译文");

    // NUL-terminated VM semantics hide trailing buffer bytes from display helpers.
    let terminated = Value::string(b"abc\0tail".to_vec());
    let bytes = terminated.as_str_bytes().unwrap();
    assert_eq!(cstr(bytes), b"abc");
    assert_eq!(display_text(bytes), "abc");
    assert_eq!(char_count(bytes), 3);
    assert_eq!(slice_units(bytes, 1, 8), b"bc");
}

#[test]
fn native_escapes_round_trip_non_roundtripping_units() {
    let corpus: &[&[u8]] = &[
        b"\x80",
        b"\xA0",
        b"\xFD",
        b"\xFE",
        b"\xFF",
        b"\x81",             // dangling lead byte
        b"\xE0",             // dangling lead byte
        b"\xF0\x40",         // user-defined (EUDC) pair
        SJIS_TEST,
        SJIS_DISPLAY,
        b"\x83\x41\x42",     // SJIS lead pair followed by ASCII
        b"mixed \x83\x65 tail",
    ];
    for raw in corpus {
        let text = decode_native(raw);
        assert_eq!(
            encode_native(&text),
            *raw,
            "raw={raw:02X?} text={text:?} must round-trip"
        );
    }
    assert_eq!(decode_native(b"\x81"), native_char(0x81).to_string());
    assert_eq!(display_text(b"\x81"), native_char(0x81).to_string());
    assert_eq!(encode_native(&decode_native(b"\x81")), vec![0x81]);
    assert_eq!(
        native_code(char::from_u32(NATIVE_ESCAPE_BASE + 0x80).unwrap()),
        Some(0x80)
    );
    assert_eq!(native_code('A'), None);
    assert_eq!(native_code('\u{100000}'), None);

    let (bytes, ok) = encode_native_checked("译A");
    assert!(!ok, "译 is not CP932 encodable");
    let mut expected = "译".as_bytes().to_vec();
    expected.push(b'A');
    assert_eq!(bytes, expected);
    let (bytes, ok) = encode_native_checked("テストA");
    assert!(ok);
    let mut expected = sjis_test();
    expected.push(b'A');
    assert_eq!(bytes, expected);
}

#[test]
fn mixed_sjis_and_utf8_units_slice_and_count() {
    let mut mixed = sjis_test();
    mixed.extend_from_slice("译文".as_bytes());
    mixed.extend_from_slice(b"ABC");
    assert_eq!(display_text(&mixed), "テスト译文ABC");

    let units = char_units(&mixed);
    assert_eq!(units.len(), 8, "{units:02X?}");
    assert_eq!(units.concat(), mixed);
    assert_eq!(char_count(&mixed), 8);
    assert_eq!(display_text(&slice_units(&mixed, 2, 4)), "ト译文A");
    assert_eq!(display_text(&strleft(&mixed, 3)), "テスト");
    assert_eq!(display_text(&strright(&mixed, 3)), "ABC");
    assert_eq!(display_text(&strmid(&mixed, 3, 2)), "译文");
    assert_eq!(display_text(&strleft(&mixed, -1)), "テスト译文ABC");
    assert_eq!(display_text(&strmid(&mixed, 6, -1)), "BC");
    assert!(strmid(&mixed, -1, 2).is_empty());
    assert!(slice_units(&mixed, 8, 2).is_empty());

    let mut terminated = mixed.clone();
    terminated.extend_from_slice(b"\0ignored");
    assert_eq!(char_count(&terminated), 8);
    assert_eq!(display_text(&terminated), "テスト译文ABC");
    assert_eq!(display_text(&slice_units(&terminated, 6, 10)), "BC");
}

#[test]
fn normalization_compare_and_hashes_equate_encodings() {
    let sjis = sjis_test();
    let utf8 = "テスト".as_bytes().to_vec();
    assert_eq!(normalize_for_native(&utf8), sjis);
    assert_eq!(normalize_for_native(&sjis), sjis);
    assert_eq!(normalize_for_native(b"plain ascii"), b"plain ascii".to_vec());
    assert_eq!(hash_name(&utf8), hash_name(&sjis));
    assert_eq!(crc32_folded(&utf8), crc32_folded(&sjis));
    assert_eq!(compare(&utf8, &sjis, true), 0);
    assert_eq!(compare(&utf8, &sjis, false), 0);

    assert_eq!(compare(b"abc", b"ABC", false), 0);
    assert_eq!(compare(b"abc", b"ABC", true), 1);
    assert_eq!(compare(b"ABC", b"abc", true), -1);

    let greek_lower = "α".as_bytes();
    let greek_upper = "Α".as_bytes();
    assert_eq!(fold("Α"), "α");
    assert_eq!(fold_with_case("Α", StringCase::LatinFullwidth), "Α");
    assert_eq!(
        compare_with_case(greek_lower, greek_upper, false, StringCase::Cp932),
        0
    );
    assert_ne!(
        compare_with_case(greek_lower, greek_upper, false, StringCase::LatinFullwidth),
        0
    );
}

#[test]
fn fold_upper_wildcard_and_search_over_mixed_bytes() {
    let mut sjis_upper_src = b"abc".to_vec();
    sjis_upper_src.extend_from_slice(SJIS_TEST);
    let mut expected = b"ABC".to_vec();
    expected.extend_from_slice(SJIS_TEST);
    assert_eq!(uppercase_bytes(&sjis_upper_src), expected);

    let mut sjis_mixed = sjis_test();
    sjis_mixed.extend_from_slice(b"ABC");
    let mut sjis_folded = sjis_test();
    sjis_folded.extend_from_slice(b"abc");
    assert_eq!(fold_bytes(&sjis_mixed), sjis_folded);
    // UTF-8 source keeps its pure UTF-8 storage convention after folding.
    assert_eq!(fold_bytes("译文ABC".as_bytes()), "译文abc".as_bytes());

    assert!(wildcard_match(b"\x83\x65*", &sjis_test()));
    assert!(wildcard_match(&sjis_test(), &sjis_test()));
    assert!(!wildcard_match(b"TEST", &sjis_test()));

    let mut mixed = sjis_test();
    mixed.extend_from_slice("译文".as_bytes());
    mixed.extend_from_slice(b"ABC");
    assert_eq!(find(&mixed, "译文".as_bytes(), true), 3);
    assert_eq!(find(&mixed, b"abc", false), 5);
    assert_eq!(find(&mixed, b"ZZ", false), -1);
}

#[test]
fn split_and_atoi_public_rules() {
    let csv = b"a, b ,\"c d\",e";
    assert_eq!(split_count(csv), 4);
    assert_eq!(split_field(csv, 0), b"a");
    assert_eq!(split_field(csv, 1), b"b");
    assert_eq!(split_field(csv, 2), b"c d");
    assert_eq!(split_field(csv, 3), b"e");
    assert!(split_field(csv, 4).is_empty());
    assert!(split_field(csv, -1).is_empty());

    assert_eq!(parse_atoi_with_mode(b"4294967297", IntegerParse::Wrap32), 1);
    assert_eq!(
        parse_atoi_with_mode(b"4294967297", IntegerParse::Saturate32),
        i32::MAX
    );
    assert_eq!(
        parse_atoi_with_mode(b"-99999999999", IntegerParse::Saturate32),
        i32::MIN
    );
    assert_eq!(parse_atoi_with_mode(b"  +42xyz", IntegerParse::Wrap32), 42);
    assert_eq!(parse_atoi_with_mode(b"xyz", IntegerParse::Wrap32), 0);
}
