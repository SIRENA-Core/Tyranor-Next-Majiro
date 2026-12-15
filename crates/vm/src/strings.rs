//! Reversible CP932 / UTF-8 display-string layer.
//!
//! VM string values are raw bytes: original scripts carry CP932 (Windows-31J)
//! bytes, IRv2 `utf8` payloads and translation patches inject UTF-8 bytes, and
//! concatenation mixes both. The reference emulator
//! (`player/runtime/majiro_strings.lua`) keeps VM strings as UTF-8 display
//! text and maps every native CP932 unit which cannot round-trip through its
//! strict codec to a plane-15 private-use character (U+F0000 + unit code).
//! This module keeps ReMajiro's raw-byte storage and implements the same
//! reversible mapping at the boundaries:
//!
//! * [`display_text`] / [`char_units`] split mixed VM bytes into display
//!   units, trying a strict UTF-8 scalar first and falling back to one SJIS
//!   unit (lead+trail or single byte).
//! * [`decode_native`] interprets raw bytes as pure native CP932 units and
//!   escapes non-round-tripping units as plane-15 PUA characters.
//! * [`encode_native`] / [`normalize_for_native`] restore native CP932 bytes
//!   (PUA escapes become their original bytes, encodable characters become
//!   CP932) for hashing and native comparisons.

use crate::controls::{IntegerParse, StringCase};
use encoding_rs::{EncoderResult, SHIFT_JIS};

/// First plane-15 private-use scalar used for native byte escapes.
pub const NATIVE_ESCAPE_BASE: u32 = 0xF0000;

#[inline]
pub fn is_sjis_lead(byte: u8) -> bool {
    matches!(byte, 0x81..=0x9F | 0xE0..=0xFC)
}

/// NUL-terminated view of a VM string buffer, as the original C runtime sees it.
#[inline]
pub fn cstr(bytes: &[u8]) -> &[u8] {
    bytes.split(|&byte| byte == 0).next().unwrap_or(bytes)
}

/// Plane-15 private-use character for a native byte unit `code`
/// (single byte, or `lead * 256 + trail` for a two-byte unit).
#[inline]
pub fn native_char(code: u32) -> char {
    char::from_u32(NATIVE_ESCAPE_BASE + (code & 0xFFFF)).expect("plane 15 private use scalar")
}

/// Reverse of [`native_char`]. Only U+F0000..=U+FFFFF are native escapes;
/// that range is exactly the emulator's UTF-8 pattern
/// `\xF3[\xB0-\xBF][\x80-\xBF][\x80-\xBF]`.
#[inline]
pub fn native_code(ch: char) -> Option<u32> {
    let value = ch as u32;
    if (NATIVE_ESCAPE_BASE..=0xFFFFF).contains(&value) {
        Some(value - NATIVE_ESCAPE_BASE)
    } else {
        None
    }
}

fn push_native_bytes(out: &mut Vec<u8>, code: u32) {
    if code < 0x100 {
        out.push(code as u8);
    } else {
        out.push((code >> 8) as u8);
        out.push((code & 0xFF) as u8);
    }
}

/// Strict CP932 encoding: `None` if any character is unmappable.
pub fn encode_cp932_strict(text: &str) -> Option<Vec<u8>> {
    let mut encoder = SHIFT_JIS.new_encoder();
    let mut out = Vec::with_capacity(text.len() + 8);
    let mut buffer = [0u8; 16];
    let mut rest = text;
    loop {
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(rest, &mut buffer, true);
        out.extend_from_slice(&buffer[..written]);
        rest = &rest[read..];
        match result {
            EncoderResult::InputEmpty => return Some(out),
            EncoderResult::OutputFull => {
                if read == 0 && written == 0 {
                    return None;
                }
            }
            EncoderResult::Unmappable(_) => return None,
        }
    }
}

/// Strict CP932 encoding which also decodes back to the identical text;
/// this is the "store as SJIS bytes" condition of [`crate::Value::string_text`].
pub fn encode_cp932_exact(text: &str) -> Option<Vec<u8>> {
    let bytes = encode_cp932_strict(text)?;
    let (decoded, _, had_errors) = SHIFT_JIS.decode(&bytes);
    (!had_errors && decoded == text).then_some(bytes)
}

fn decode_sjis_unit_exact(unit: &[u8]) -> Option<String> {
    let (decoded, _, had_errors) = SHIFT_JIS.decode(unit);
    if had_errors {
        return None;
    }
    match encode_cp932_strict(&decoded) {
        Some(bytes) if bytes == unit => Some(decoded.into_owned()),
        _ => None,
    }
}

fn escape_native_unit(out: &mut String, unit: &[u8]) {
    let code = if unit.len() == 1 {
        unit[0] as u32
    } else {
        (unit[0] as u32) << 8 | unit[1] as u32
    };
    out.push(native_char(code));
}

/// Decode raw native CP932 bytes into display text, escaping any SJIS unit
/// which does not strictly round-trip as a plane-15 PUA character. This is the
/// emulator's `native_decoder`: `encode_native(decode_native(raw)) == raw` for
/// every raw byte string.
pub fn decode_native(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first < 0x80 {
            out.push(first as char);
            index += 1;
            continue;
        }
        let count = if is_sjis_lead(first) && index + 1 < bytes.len() { 2 } else { 1 };
        let unit = &bytes[index..index + count];
        match decode_sjis_unit_exact(unit) {
            Some(text) => out.push_str(&text),
            None => escape_native_unit(&mut out, unit),
        }
        index += count;
    }
    out
}

/// Longest strict UTF-8 multi-byte scalar (2, 3 or 4 bytes, including the
/// four-byte plane-15 PUA escapes) at the start of `bytes`.
fn utf8_multibyte_len(bytes: &[u8]) -> Option<usize> {
    let first = *bytes.first()?;
    let len = match first {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let slice = bytes.get(..len)?;
    std::str::from_utf8(slice).ok().map(|_| len)
}

/// Length in bytes of the display unit starting at `bytes[0]` (must be
/// non-empty). Mixed VM strings try a strict UTF-8 scalar first and otherwise
/// consume one SJIS unit.
///
/// Ambiguity: SJIS lead bytes 0xE0..=0xFC overlap UTF-8 three/four-byte
/// leads, and half-width katakana bytes 0xC2..=0xDF overlap two-byte UTF-8
/// leads followed by 0x80..=0xBF. Real CP932 text only trips the UTF-8 path
/// when two or three consecutive native bytes happen to form a strict UTF-8
/// scalar (the emulator never sees this because its strings are display
/// text). Preferring UTF-8 is what makes translated IRv2 payloads, including
/// embedded strings, count and slice by code point; the reverse ambiguity
/// remains inherent to storing both encodings in one byte buffer.
fn unit_len(bytes: &[u8]) -> usize {
    let first = bytes[0];
    if first < 0x80 {
        return 1;
    }
    if let Some(len) = utf8_multibyte_len(bytes) {
        return len;
    }
    if is_sjis_lead(first) && bytes.len() > 1 { 2 } else { 1 }
}

/// Display units of a raw VM byte string (no NUL truncation; callers use
/// [`cstr`] or the cstr-aware helpers below).
pub fn char_units(bytes: &[u8]) -> Vec<&[u8]> {
    let mut units = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let len = unit_len(&bytes[index..]);
        units.push(&bytes[index..index + len]);
        index += len;
    }
    units
}

fn display_all(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first < 0x80 {
            out.push(first as char);
            index += 1;
            continue;
        }
        if let Some(len) = utf8_multibyte_len(&bytes[index..]) {
            out.push_str(std::str::from_utf8(&bytes[index..index + len]).expect("strict utf-8"));
            index += len;
            continue;
        }
        let count = if is_sjis_lead(first) && index + 1 < bytes.len() { 2 } else { 1 };
        let unit = &bytes[index..index + count];
        match decode_sjis_unit_exact(unit) {
            Some(text) => out.push_str(&text),
            None => escape_native_unit(&mut out, unit),
        }
        index += count;
    }
    out
}

/// Display text of a NUL-terminated VM byte string: strict UTF-8 scalars are
/// kept as text, SJIS units decode strictly, and non-round-tripping SJIS units
/// become plane-15 PUA escapes.
pub fn display_text(bytes: &[u8]) -> String {
    display_all(cstr(bytes))
}

/// Encode display text to native CP932 bytes and report whether every
/// character was encodable. PUA escapes restore their raw native bytes; other
/// characters encode strictly as CP932; unencodable characters keep their
/// UTF-8 bytes.
///
/// The emulator's `native_encoder` calls its strict codec and raises on
/// unencodable text (only PUA units fall back to raw bytes); ReMajiro never
/// fails a script syscall for translated text, so it keeps such characters as
/// UTF-8. That preserves distinctness and deterministic ordering in the
/// emulator's `compare()` sense ("replacing with '?' would make unrelated
/// translated lines equal") and still lets the mixed output round-trip
/// through [`display_text`].
pub fn encode_native_checked(text: &str) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(text.len() + 8);
    let mut encodable = true;
    let mut encoder = SHIFT_JIS.new_encoder();
    let mut buffer = [0u8; 16];
    for ch in text.chars() {
        if let Some(code) = native_code(ch) {
            push_native_bytes(&mut out, code);
            continue;
        }
        let mut utf8 = [0u8; 4];
        let encoded = ch.encode_utf8(&mut utf8);
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(encoded, &mut buffer, true);
        if matches!(result, EncoderResult::InputEmpty) && read == encoded.len() {
            out.extend_from_slice(&buffer[..written]);
        } else {
            encodable = false;
            out.extend_from_slice(encoded.as_bytes());
        }
    }
    (out, encodable)
}

pub fn encode_native(text: &str) -> Vec<u8> {
    encode_native_checked(text).0
}

/// Native CP932 normalization of a VM mixed byte string for hashing and
/// native boundaries: UTF-8 units become CP932 when encodable, PUA escapes
/// become their raw bytes, and SJIS bytes round-trip unchanged.
pub fn normalize_for_native(bytes: &[u8]) -> Vec<u8> {
    let bytes = cstr(bytes);
    if bytes.is_ascii() {
        return bytes.to_vec();
    }
    encode_native(&display_all(bytes))
}

/// Emulator `fold()` / `$strlwr$` with the `string_case` switch: ASCII and
/// full-width Latin always fold; the CP932 multibyte (Greek/Cyrillic) table
/// only applies in [`StringCase::Cp932`].
pub fn fold_with_case(text: &str, case: StringCase) -> String {
    text.chars().map(|ch| fold_char(ch, case)).collect()
}

/// Legacy (`Cp932`) folding.
pub fn fold(text: &str) -> String {
    fold_with_case(text, StringCase::Cp932)
}

fn fold_char(ch: char, case: StringCase) -> char {
    match ch {
        'A'..='Z' => (ch as u8 + 32) as char,
        '\u{FF21}'..='\u{FF3A}' => char::from_u32(ch as u32 + 0x20).expect("fullwidth lower"),
        '\u{0391}'..='\u{03A1}' | '\u{03A3}'..='\u{03A9}' if case == StringCase::Cp932 => {
            char::from_u32(ch as u32 + 0x20).expect("greek lower")
        }
        '\u{0410}'..='\u{042F}' if case == StringCase::Cp932 => {
            char::from_u32(ch as u32 + 0x20).expect("cyrillic lower")
        }
        '\u{0401}' if case == StringCase::Cp932 => '\u{0451}',
        _ => ch,
    }
}

/// Emulator `uppercase()` / `$strupr$` with the `string_case` switch.
pub fn uppercase_with_case(text: &str, case: StringCase) -> String {
    text.chars().map(|ch| upper_char(ch, case)).collect()
}

/// Legacy (`Cp932`) uppercase.
pub fn uppercase(text: &str) -> String {
    uppercase_with_case(text, StringCase::Cp932)
}

fn upper_char(ch: char, case: StringCase) -> char {
    match ch {
        'a'..='z' => (ch as u8 - 32) as char,
        '\u{FF41}'..='\u{FF5A}' => char::from_u32(ch as u32 - 0x20).expect("fullwidth upper"),
        '\u{03B1}'..='\u{03C1}' | '\u{03C3}'..='\u{03C9}' if case == StringCase::Cp932 => {
            char::from_u32(ch as u32 - 0x20).expect("greek upper")
        }
        '\u{0430}'..='\u{044F}' if case == StringCase::Cp932 => {
            char::from_u32(ch as u32 - 0x20).expect("cyrillic upper")
        }
        '\u{0451}' if case == StringCase::Cp932 => '\u{0401}',
        _ => ch,
    }
}

/// Encode text produced by a whole-string operator while keeping the input's
/// storage convention: pure native input (including PUA-escaped EUDC or
/// duplicate CP932 units) stays native byte-for-byte, while text that came
/// from UTF-8/translated bytes is stored as CP932 when the whole result
/// round-trips and as pure UTF-8 otherwise (the `Value::string_text` rule),
/// so no byte-wise mix is introduced for display.
fn encode_text_output(input: &[u8], output: &str) -> Vec<u8> {
    let input = cstr(input);
    if normalize_for_native(input) == input {
        return encode_native(output);
    }
    encode_cp932_exact(output).unwrap_or_else(|| output.as_bytes().to_vec())
}

/// `$strlwr$` with the `string_case` switch.
pub fn fold_bytes_with_case(bytes: &[u8], case: StringCase) -> Vec<u8> {
    let folded = fold_with_case(&display_text(bytes), case);
    encode_text_output(bytes, &folded)
}

/// `$strlwr$`: fold the mixed VM string and return the folded bytes.
pub fn fold_bytes(bytes: &[u8]) -> Vec<u8> {
    fold_bytes_with_case(bytes, StringCase::Cp932)
}

/// `$strupr$` with the `string_case` switch.
pub fn uppercase_bytes_with_case(bytes: &[u8], case: StringCase) -> Vec<u8> {
    let uppercased = uppercase_with_case(&display_text(bytes), case);
    encode_text_output(bytes, &uppercased)
}

/// `$strupr$`: uppercase the mixed VM string and return the uppercased bytes.
pub fn uppercase_bytes(bytes: &[u8]) -> Vec<u8> {
    uppercase_bytes_with_case(bytes, StringCase::Cp932)
}

/// Emulator `byte_characters`: native bytes grouped into character codes
/// (`lead * 256 + trail`, or the byte itself). A dangling lead contributes
/// `lead * 256` with a zero trail byte.
fn cp932_codes(bytes: &[u8]) -> Vec<u32> {
    let mut codes = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        index += 1;
        if is_sjis_lead(first) {
            let second = bytes.get(index).copied().unwrap_or(0);
            index += 1;
            codes.push(u32::from(first) << 8 | u32::from(second));
        } else {
            codes.push(u32::from(first));
        }
    }
    codes
}

fn compare_cp932_codes(left: &[u8], right: &[u8]) -> i32 {
    let left = cp932_codes(left);
    let right = cp932_codes(right);
    for index in 0..left.len().max(right.len()) {
        let l = left.get(index).copied().unwrap_or(0);
        let r = right.get(index).copied().unwrap_or(0);
        if l != r {
            return if l < r { -1 } else { 1 };
        }
    }
    0
}

/// Emulator `compare(a, b, sensitive)` with the `string_case` switch: folded
/// (unless `sensitive`) display text, encoded to CP932. `Cp932` orders by
/// multibyte character codes; `LatinFullwidth` orders by CP932 bytes. When
/// either side contains Unicode absent from CP932 the comparison falls back
/// to the folded display text's UTF-8 byte order, matching the emulator's
/// `pcall` fallback (never '?' substitution).
pub fn compare_with_case(a: &[u8], b: &[u8], sensitive: bool, case: StringCase) -> i32 {
    let a_raw = cstr(a);
    let b_raw = cstr(b);
    if a_raw.is_ascii() && b_raw.is_ascii() {
        let len = a_raw.len().max(b_raw.len());
        for index in 0..len {
            let mut l = a_raw.get(index).copied().unwrap_or(0);
            let mut r = b_raw.get(index).copied().unwrap_or(0);
            if !sensitive {
                l = l.to_ascii_lowercase();
                r = r.to_ascii_lowercase();
            }
            if l != r {
                return if l < r { -1 } else { 1 };
            }
        }
        return 0;
    }
    let mut left = display_text(a_raw);
    let mut right = display_text(b_raw);
    if !sensitive {
        left = fold_with_case(&left, case);
        right = fold_with_case(&right, case);
    }
    if left == right {
        return 0;
    }
    let (left_native, left_ok) = encode_native_checked(&left);
    let (right_native, right_ok) = encode_native_checked(&right);
    if !(left_ok && right_ok) {
        return if left < right { -1 } else { 1 };
    }
    match case {
        StringCase::Cp932 => compare_cp932_codes(&left_native, &right_native),
        StringCase::LatinFullwidth => match left_native.cmp(&right_native) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        },
    }
}

/// Legacy (`Cp932`) comparison.
pub fn compare(a: &[u8], b: &[u8], sensitive: bool) -> i32 {
    compare_with_case(a, b, sensitive, StringCase::Cp932)
}

/// `$strstr` with the emulator's `string_search_case_sensitive`,
/// `empty_search_absent` and `string_case` options. An empty haystack is
/// reported as absent (`-1`) when `empty_search_absent` is set; other empty
/// needles match at index 0.
pub fn find_with_options(
    haystack: &[u8],
    needle: &[u8],
    case_sensitive: bool,
    empty_search_absent: bool,
    case: StringCase,
) -> i32 {
    let hay_raw = cstr(haystack);
    if empty_search_absent && hay_raw.is_empty() {
        return -1;
    }
    let hay = display_text(hay_raw);
    let ndl = display_text(needle);
    let (folded_hay, folded_ndl);
    let (search_hay, search_ndl) = if case_sensitive {
        (hay.as_str(), ndl.as_str())
    } else {
        folded_hay = fold_with_case(&hay, case);
        folded_ndl = fold_with_case(&ndl, case);
        (folded_hay.as_str(), folded_ndl.as_str())
    };
    match search_hay.find(search_ndl) {
        Some(byte) => search_hay[..byte].chars().count() as i32,
        None => -1,
    }
}

/// `$strstr` legacy form: character index of `needle` in `haystack`, or -1.
/// Search runs over display text so SJIS and UTF-8 spellings of the same text
/// match and the result counts display characters.
pub fn find(haystack: &[u8], needle: &[u8], case_sensitive: bool) -> i32 {
    find_with_options(haystack, needle, case_sensitive, false, StringCase::Cp932)
}

/// Folded display text encoded to native CP932 bytes (UTF-8 kept for
/// unencodable characters). Emulator `$strmatch` and `$crc32str` both encode
/// their folded text through the native CP932 encoder before comparing bytes,
/// regardless of how the string was stored.
fn native_folded_with_case(bytes: &[u8], case: StringCase) -> Vec<u8> {
    encode_native(&fold_with_case(&display_text(bytes), case))
}

/// `$strmatch` with the `string_case` switch: original symmetric prefix
/// matcher over folded native bytes. `*` on either side accepts the remaining
/// suffix immediately (the suffix after `*` is never checked), `?` on either
/// side matches one byte.
pub fn wildcard_match_with_case(a: &[u8], b: &[u8], case: StringCase) -> bool {
    let left = native_folded_with_case(a, case);
    let right = native_folded_with_case(b, case);
    let len = left.len().max(right.len());
    for index in 0..=len {
        let l = left.get(index).copied().unwrap_or(0);
        let r = right.get(index).copied().unwrap_or(0);
        if l == b'*' || r == b'*' {
            return true;
        }
        if l == 0 || r == 0 {
            return l == r;
        }
        if l != b'?' && r != b'?' && l != r {
            return false;
        }
    }
    true
}

/// Legacy (`Cp932`) `$strmatch`.
pub fn wildcard_match(a: &[u8], b: &[u8]) -> bool {
    wildcard_match_with_case(a, b, StringCase::Cp932)
}

/// Slice display units of a mixed VM string (NUL-terminated, like the
/// emulator's `slice`). Out-of-range starts return empty; the end clamps.
pub fn slice_units(bytes: &[u8], start: usize, count: usize) -> Vec<u8> {
    let bytes = cstr(bytes);
    if count == 0 || start >= bytes.len() {
        return Vec::new();
    }
    if bytes.is_ascii() {
        let end = start.saturating_add(count).min(bytes.len());
        return bytes[start..end].to_vec();
    }
    let mut offsets = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        offsets.push(index);
        index += unit_len(&bytes[index..]);
    }
    if start >= offsets.len() {
        return Vec::new();
    }
    offsets.push(bytes.len());
    let end = start.saturating_add(count).min(offsets.len() - 1);
    bytes[offsets[start]..offsets[end]].to_vec()
}

/// Number of display characters in the NUL-terminated mixed string.
pub fn char_count(bytes: &[u8]) -> usize {
    let bytes = cstr(bytes);
    if bytes.is_ascii() {
        return bytes.len();
    }
    let mut count = 0;
    let mut index = 0;
    while index < bytes.len() {
        index += unit_len(&bytes[index..]);
        count += 1;
    }
    count
}

/// `$strleft$`: negative length returns the whole string.
pub fn strleft(bytes: &[u8], length: i32) -> Vec<u8> {
    if length < 0 {
        return cstr(bytes).to_vec();
    }
    slice_units(bytes, 0, length as usize)
}

/// `$strright$`: negative length returns the whole string.
pub fn strright(bytes: &[u8], length: i32) -> Vec<u8> {
    if length < 0 {
        return cstr(bytes).to_vec();
    }
    let length = length as usize;
    let start = char_count(bytes).saturating_sub(length);
    slice_units(bytes, start, length)
}

/// `$strmid$`: negative start returns empty; negative length takes everything
/// from `start` to the end of the string.
pub fn strmid(bytes: &[u8], start: i32, length: i32) -> Vec<u8> {
    if start < 0 {
        return Vec::new();
    }
    let count = if length < 0 { char_count(bytes) } else { length as usize };
    slice_units(bytes, start as usize, count)
}

fn trim_field_whitespace(mut raw: &[u8]) -> &[u8] {
    while raw.first().is_some_and(|&byte| byte <= 0x20) {
        raw = &raw[1..];
    }
    while raw.last().is_some_and(|&byte| byte <= 0x20) {
        raw = &raw[..raw.len() - 1];
    }
    if raw.len() >= 2 && raw[0] == b'"' && raw[raw.len() - 1] == b'"' {
        raw = &raw[1..raw.len() - 1];
    }
    raw
}

/// Number of comma-separated fields (`$num_strsplit`): commas + 1.
pub fn split_count(bytes: &[u8]) -> usize {
    let bytes = cstr(bytes);
    bytes.iter().filter(|&&byte| byte == b',').count().saturating_add(1)
}

/// `$strsplit$`: select a comma-separated field, trimming bytes <= 0x20 and
/// one pair of surrounding quotes like the original 0x430AA8 routine.
/// Negative or out-of-range indexes yield an empty string.
pub fn split_field(bytes: &[u8], index: i32) -> Vec<u8> {
    if index < 0 {
        return Vec::new();
    }
    let bytes = cstr(bytes);
    let mut start = 0;
    for _ in 0..index {
        match bytes[start..].iter().position(|&byte| byte == b',') {
            Some(offset) => start += offset + 1,
            None => return Vec::new(),
        }
    }
    let end = bytes[start..]
        .iter()
        .position(|&byte| byte == b',')
        .map_or(bytes.len(), |offset| start + offset);
    trim_field_whitespace(&bytes[start..end]).to_vec()
}

/// `$crc32str` with the `string_case` switch: fold then encode to native
/// CP932 bytes, then CRC32 (signed result is produced by the caller).
pub fn crc32_folded_with_case(bytes: &[u8], case: StringCase) -> u32 {
    formats::crypto::crc32(&native_folded_with_case(bytes, case))
}

/// Legacy (`Cp932`) `$crc32str`: fold then encode to native CP932 bytes, then
/// CRC32 (signed result is produced by the caller); matches the emulator's
/// `crc(fold(text))` for all CP932-representable text.
pub fn crc32_folded(bytes: &[u8]) -> u32 {
    crc32_folded_with_case(bytes, StringCase::Cp932)
}

/// Emulator `strings.hash`: CRC32 of the native-normalized name without case
/// folding (used for function/event hashes, not `$crc32str`).
pub fn hash_name(bytes: &[u8]) -> u32 {
    formats::crypto::crc32(&normalize_for_native(bytes))
}

/// Emulator `$atoi` with `integer_parse` switch. Leading C whitespace and an
/// optional sign are accepted; `Wrap32` accumulates modulo 2^32, `Saturate32`
/// clamps to the signed 32-bit range and stops at the first overflow.
pub fn parse_atoi_with_mode(s: &[u8], mode: IntegerParse) -> i32 {
    let mut i = 0;
    while i < s.len()
        && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
    {
        i += 1;
    }
    let mut negative = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        negative = s[i] == b'-';
        i += 1;
    }
    let digits_start = i;
    let mut result: u64 = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        let digit = u64::from(s[i] - b'0');
        match mode {
            IntegerParse::Wrap32 => {
                result = (result * 10 + digit) & 0xFFFF_FFFF;
            }
            IntegerParse::Saturate32 => {
                let limit: u64 = if negative { 2_147_483_648 } else { 2_147_483_647 };
                result = result * 10 + digit;
                if result > limit {
                    result = limit;
                    break;
                }
            }
        }
        i += 1;
    }
    if i == digits_start {
        return 0;
    }
    let signed = if negative { -(result as i64) } else { result as i64 };
    ((signed + 2_147_483_648).rem_euclid(4_294_967_296) - 2_147_483_648) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sjis(text: &str) -> Vec<u8> {
        encode_cp932_strict(text).expect("test text must be CP932")
    }

    #[test]
    fn native_escape_encoding_matches_emulator_pattern() {
        let mut buf = [0u8; 4];
        let low = native_char(0).encode_utf8(&mut buf);
        assert_eq!(low.as_bytes(), [0xF3, 0xB0, 0x80, 0x80]);
        let high = native_char(0xFFFF).encode_utf8(&mut buf);
        assert_eq!(high.as_bytes(), [0xF3, 0xBF, 0xBF, 0xBF]);
        for code in [0u32, 1, 0x7F, 0x80, 0xFF, 0x100, 0x8140, 0xFFFF] {
            assert_eq!(native_code(native_char(code)), Some(code));
        }
        assert_eq!(native_code('\u{EFFF}'), None);
        assert_eq!(native_code('\u{100000}'), None);
        assert_eq!(native_code('あ'), None);
    }

    #[test]
    fn single_byte_units_round_trip_exhaustively() {
        for byte in 0u8..=255 {
            let raw = [byte];
            let text = decode_native(&raw);
            assert_eq!(encode_native(&text), raw, "single byte {byte:#04X}");
            if byte < 0x80 {
                assert_eq!(text, (byte as char).to_string());
            }
        }
        // A dangling SJIS lead becomes its plane-15 escape and back.
        assert_eq!(decode_native(&[0x81]), "\u{F0081}".to_string());
        assert_eq!(encode_native("\u{F0081}"), vec![0x81]);
        // An invalid pair keeps both bytes through one escape.
        assert_eq!(decode_native(&[0x81, 0x00]), "\u{F8100}".to_string());
        assert_eq!(encode_native("\u{F8100}"), vec![0x81, 0x00]);
    }

    #[test]
    fn double_byte_units_round_trip_exhaustively() {
        let mut escaped = 0usize;
        for lead in 0u8..=255 {
            for trail in 0u8..=255 {
                let raw = [lead, trail];
                let text = decode_native(&raw);
                assert_eq!(encode_native(&text), raw, "unit {raw:02X?}");
                if text.chars().any(|ch| native_code(ch).is_some()) {
                    escaped += 1;
                }
            }
        }
        assert!(escaped > 0, "codec must escape at least the invalid pairs");
    }

    #[test]
    fn decode_native_handles_real_mixed_native_path() {
        let raw: Vec<u8> = vec![
            0x3c, 0x6c, 0x65, 0x66, 0x74, 0x3e, 0x5c, 0x5c, 0x61, 0x72, 0x75, 0x72, 0x75, 0x5c,
            0xe3, 0x81, 0xad, 0xe3, 0x81, 0x93, 0x31, 0x37, 0xe4, 0xbd, 0x9c, 0xe7, 0x9b, 0xae,
            0x5c, 0x40, 0xe5, 0xae, 0x9f, 0xe8, 0xa1, 0x8c, 0xe7, 0x92, 0xb0, 0xe5, 0xa2, 0x83,
            0x5c, 0x66, 0x61, 0x73, 0x74, 0x64, 0x61, 0x74, 0x61, 0x3c, 0x2f, 0x6c, 0x65, 0x66,
            0x74, 0x3e, 0x2a,
        ];
        let text = decode_native(&raw);
        assert_eq!(encode_native(&text), raw);
    }

    #[test]
    fn mixed_display_units_and_slicing() {
        let mut mixed = sjis("あいう");
        mixed.extend_from_slice("中文abc".as_bytes());
        assert_eq!(display_text(&mixed), "あいう中文abc");
        assert_eq!(char_count(&mixed), 8);
        let units = char_units(&mixed);
        assert_eq!(units.len(), 8);
        assert_eq!(units[0], &sjis("あ")[..]);
        assert_eq!(units[3], "中".as_bytes());
        let joined: Vec<u8> = units.concat();
        assert_eq!(joined, mixed);

        // Slices stay on display-unit boundaries (never split UTF-8 scalars).
        assert_eq!(display_text(&slice_units(&mixed, 1, 5)), "いう中文a");
        assert_eq!(display_text(&strleft(&mixed, 2)), "あい");
        assert_eq!(display_text(&strright(&mixed, 3)), "abc");
        assert_eq!(display_text(&strmid(&mixed, 2, 4)), "う中文a");
        assert_eq!(display_text(&strleft(&mixed, -1)), "あいう中文abc");
        assert_eq!(display_text(&strright(&mixed, -5)), "あいう中文abc");
        assert_eq!(strmid(&mixed, -1, 3), Vec::<u8>::new());
        assert_eq!(display_text(&strmid(&mixed, 5, -1)), "abc");
        assert_eq!(display_text(&strmid(&mixed, 1, 100)), "いう中文abc");
        assert_eq!(strleft(&mixed, 0), Vec::<u8>::new());
        assert_eq!(strright(&mixed, 0), Vec::<u8>::new());
        assert_eq!(strmid(&mixed, 100, 1), Vec::<u8>::new());
        // C string semantics: everything after the first NUL is invisible.
        let mut with_nul = mixed.clone();
        with_nul.push(0);
        with_nul.extend_from_slice(b"tail");
        assert_eq!(char_count(&with_nul), 8);
        assert_eq!(display_text(&with_nul), "あいう中文abc");

        // UTF-8-only text is never split inside a code point.
        let utf8 = "译文テスト".as_bytes().to_vec();
        assert_eq!(char_count(&utf8), 5);
        let piece = slice_units(&utf8, 1, 2);
        assert_eq!(piece, "文テ".as_bytes());
    }

    #[test]
    fn pua_escapes_participate_in_display_units() {
        // A dangling SJIS lead (escaped as PUA) after UTF-8 text stays one unit.
        let mut raw = "あ".as_bytes().to_vec();
        raw.push(0x81);
        assert_eq!(char_count(&raw), 2);
        assert_eq!(display_text(&raw), "あ\u{F0081}");
        assert_eq!(slice_units(&raw, 1, 1), vec![0x81]);
        assert_eq!(slice_units(&raw, 0, 1), "あ".as_bytes());
    }

    #[test]
    fn normalization_keeps_native_bytes_and_unifies_text() {
        // Pure SJIS and pure ASCII are unchanged.
        let native = sjis("あいうＡＢＣ");
        assert_eq!(normalize_for_native(&native), native);
        assert_eq!(normalize_for_native(b"ABC123"), b"ABC123".to_vec());
        // UTF-8 text becomes CP932 bytes for encodable characters.
        let utf8 = "あいうＡＢＣ".as_bytes();
        assert_eq!(normalize_for_native(utf8), native);
        // PUA escapes become the original raw bytes.
        let mut escaped = sjis("あ");
        escaped.push(0x81);
        let display = decode_native(&escaped);
        assert_eq!(normalize_for_native(display.as_bytes()), escaped);
        // UTF-8 and SJIS halves of a mixed string normalize together; a
        // character absent from CP932 keeps its UTF-8 bytes in place.
        let mut mixed = sjis("あ").to_vec();
        mixed.extend_from_slice("译文".as_bytes());
        assert_eq!(
            normalize_for_native(&mixed),
            [sjis("あ"), "译".as_bytes().to_vec(), sjis("文")].concat()
        );
        mixed.extend_from_slice(&sjis("い"));
        assert_eq!(
            normalize_for_native(&mixed),
            [sjis("あ"), "译".as_bytes().to_vec(), sjis("文"), sjis("い")].concat()
        );
    }

    #[test]
    fn fold_and_uppercase_match_emulator_tables() {
        assert_eq!(fold("ABCＡＢＣ"), "abcａｂｃ");
        assert_eq!(uppercase("abcａｂｃ"), "ABCＡＢＣ");
        assert_eq!(fold("ΑΒΓΣΩЁЯ"), "αβγσωёя");
        assert_eq!(uppercase("αβγσωёя"), "ΑΒΓΣΩЁЯ");
        // emulator tables skip final sigma and the unassigned Greek slot
        assert_eq!(uppercase("ς"), "ς");
        assert_eq!(fold("Ϊ"), "Ϊ");
        // Other Unicode case mappings are untouched (Lua C-locale lower/upper).
        assert_eq!(fold("É"), "É");
        assert_eq!(uppercase("é"), "é");
        // Full-width letters stored as CP932 bytes fold in byte form too.
        let native = sjis("ＡＢＣ");
        assert_eq!(fold_bytes(&native), sjis("ａｂｃ"));
        assert_eq!(uppercase_bytes(&sjis("ａｂｃ")), native);
        // UTF-8 spelling yields the same native result.
        assert_eq!(fold_bytes("ＡＢＣ".as_bytes()), sjis("ａｂｃ"));
        // Text with unencodable characters stays pure UTF-8 (no byte mix).
        let folded = fold_bytes("译Ａ".as_bytes());
        assert_eq!(folded, "译ａ".as_bytes());
        assert_eq!(display_text(&folded), "译ａ");
        // Pure native input keeps its exact native bytes, including EUDC units
        // which only survive as PUA escapes in display text.
        assert_eq!(decode_native(&[0xF0, 0x40]), "\u{FF040}");
        let mut eudc = vec![0xF0, 0x40];
        eudc.extend_from_slice(b"AB");
        assert_eq!(fold_bytes(&eudc), [0xF0, 0x40, b'a', b'b']);
        assert_eq!(uppercase_bytes(&[0xF0, 0x40, b'a']), [0xF0, 0x40, b'A']);
    }

    #[test]
    fn compare_orders_by_cp932_codes_with_utf8_fallback() {
        // Case-insensitive equality across encodings and full-width letters.
        assert_eq!(compare(b"ABC", b"abc", false), 0);
        assert_eq!(compare(&sjis("あ"), "あ".as_bytes(), true), 0);
        assert_eq!(compare(&sjis("Ａ"), "ａ".as_bytes(), false), 0);
        assert_eq!(compare(&sjis("あいう"), "あいう".as_bytes(), true), 0);
        // Half-width katakana (single code) sorts below a two-byte character.
        assert_eq!(compare(&sjis("ｱ"), &sjis("あ"), true), -1);
        assert_eq!(compare(&sjis("あ"), &sjis("ｱ"), true), 1);
        // Byte-character code order: 0x82A0 ("あ") < 0x82A2 ("い").
        assert_eq!(compare(&sjis("あ"), &sjis("い"), true), -1);
        // Full-width A (0x8260) sorts below full-width a (0x829F).
        assert_eq!(compare(&sjis("Ａ"), &sjis("ａ"), true), -1);
        // Case-sensitive comparison distinguishes ASCII case, folded one does not.
        assert_eq!(compare(b"a", b"A", true), 1);
        assert_eq!(compare(&sjis("Ａ"), "Ａ".as_bytes(), true), 0);
        // NUL truncation.
        assert_eq!(compare(b"same\0ignored", b"same", true), 0);
        // A PUA escape for code 0 encodes to an embedded NUL byte; code-unit
        // comparison still continues past equal zero elements like the
        // emulator's byte-character loop.
        let null_escape = native_char(0).to_string();
        assert_eq!(
            compare(format!("A{null_escape}C").as_bytes(), format!("A{null_escape}D").as_bytes(), true),
            -1
        );
        // Unencodable text falls back to UTF-8 byte order, never '?'.
        assert_eq!(compare("译A".as_bytes(), "译B".as_bytes(), true), -1);
        assert_eq!(compare("译简".as_bytes(), "测试".as_bytes(), true), 1);
        assert_eq!(compare("译简".as_bytes(), "译简".as_bytes(), true), 0);
        assert_eq!(compare("译文：A".as_bytes(), "译文：a".as_bytes(), false), 0);
    }

    #[test]
    fn strstr_counts_display_characters() {
        let hay = sjis("あいうえお");
        assert_eq!(find(&hay, &sjis("うえ"), true), 2);
        assert_eq!(find(&hay, &sjis("お"), true), 4);
        assert_eq!(find(&hay, &sjis("か"), true), -1);
        // Cross-encoding and UTF-8 text.
        assert_eq!(find(&hay, "うえ".as_bytes(), true), 2);
        let utf8 = "あいうえお".as_bytes();
        assert_eq!(find(utf8, &sjis("えお"), true), 3);
        assert_eq!(find(&sjis("AあB"), &sjis("あB"), true), 1);
        // Empty needle returns 0 (modern profile; empty_search_absent is a
        // Phase 2.1 profile switch).
        assert_eq!(find(&hay, b"", true), 0);
        assert_eq!(find(b"", b"", true), 0);
        assert_eq!(find(b"", b"a", true), -1);
        // Case-insensitive mode folds both sides; byte offsets still map to
        // character counts of the original text.
        assert_eq!(find(&sjis("ＡＢＣあ"), &sjis("ｂｃ"), false), 1);
        assert_eq!(find(&sjis("ＡＢＣあ"), &sjis("ｂｃ"), true), -1);
    }

    #[test]
    fn strmatch_matches_original_wildcard_rules() {
        let cases = [
            ("sana_b2a@02", "sana_**", true),
            ("sana_**", "sana_b2a@02", true),
            ("SANA_B2A", "sana_*", true),
            ("sana_b2a", "yuzu_*", false),
            ("abc*ignored", "abcd", true),
            ("abcd", "abc*ignored", true),
            ("ab?d", "abcd", true),
            ("abcd", "ab?d", true),
            ("ab?", "ab", false),
            ("", "*tail", true),
            ("abc", "abc", true),
            ("abc", "abcd", false),
            ("", "", true),
        ];
        for (first, second, expected) in cases {
            assert_eq!(
                wildcard_match(&sjis(first), &sjis(second)),
                expected,
                "{first:?} vs {second:?}"
            );
        }
        // Folded full-width and UTF-8 text compare as native CP932 bytes.
        assert!(wildcard_match(&sjis("ＡＢＣ"), &sjis("ａｂ*")));
        assert!(wildcard_match("あいう".as_bytes(), &sjis("あ*")));
        // '?' consumes one native byte, so a two-byte CP932 character needs two.
        assert!(!wildcard_match(&sjis("あ"), b"?"));
        assert!(wildcard_match(&sjis("あ"), b"??"));
    }

    #[test]
    fn split_rules_match_original_machine_code() {
        let cases: &[(&str, i32, &str)] = &[
            ("cgmode_off, cgmode_on, cgmode_push", 1, "cgmode_on"),
            ("  \"mode off\" , \"mode on\" ", 0, "mode off"),
            (", ,CG, ", 1, ""),
            (", ,CG, ", 2, "CG"),
            ("space　, 全角　 ", 1, "全角　"),
            ("A,B", 5, ""),
            ("A,B", -1, ""),
            ("A,B", 2, ""),
            ("A\0,B", 1, ""),
            ("A\0,B", 0, "A"),
        ];
        for &(text, index, expected) in cases {
            assert_eq!(
                String::from_utf8(split_field(text.as_bytes(), index)).unwrap(),
                expected,
                "{text:?}[{index}]"
            );
        }
        assert_eq!(split_count(b"cgmode_off, cgmode_on, cgmode_push"), 3);
        assert_eq!(split_count(b",,"), 3);
        assert_eq!(split_count(b""), 1);
        assert_eq!(split_count(b"A\0,B"), 1);
        // UTF-8 fields split on the same ASCII comma.
        assert_eq!(split_count("甲,乙,丙".as_bytes()), 3);
        assert_eq!(split_field("甲,乙,丙".as_bytes(), 1), "乙".as_bytes());
    }

    #[test]
    fn crc_and_name_hash_normalize_encodings() {
        let sjis_text = sjis("あいうABC");
        let utf8_text = "あいうABC".as_bytes();
        assert_ne!(sjis_text, utf8_text);
        // Same text in either encoding hashes identically after folding.
        assert_eq!(crc32_folded(&sjis_text), crc32_folded(utf8_text));
        assert_eq!(crc32_folded(&sjis_text), formats::crypto::crc32(&sjis("あいうabc")));
        let mixed = [sjis("あいう"), "ABC".as_bytes().to_vec()].concat();
        assert_eq!(crc32_folded(&mixed), crc32_folded(utf8_text));
        // Full-width case folds before hashing.
        assert_eq!(crc32_folded(&sjis("Ａ")), formats::crypto::crc32(&sjis("ａ")));
        // names hash without folding.
        assert_eq!(hash_name(&sjis("あ")), formats::crypto::crc32(&sjis("あ")));
        assert_eq!(hash_name("あ".as_bytes()), formats::crypto::crc32(&sjis("あ")));
        assert_ne!(hash_name(b"Abc"), hash_name(b"abc"));
        // Unencodable characters keep deterministic, distinct UTF-8 bytes.
        assert_ne!(crc32_folded("译简".as_bytes()), crc32_folded("测试".as_bytes()));
        assert_eq!(crc32_folded("译简".as_bytes()), crc32_folded("译简".as_bytes()));
        // Mixed SJIS/UTF-8 and pure UTF-8 spellings of the same text agree.
        let mixed_half = ["译".as_bytes(), &sjis("文")].concat();
        assert_eq!(crc32_folded(&mixed_half), crc32_folded("译文".as_bytes()));
    }

    #[test]
    fn ascii_and_sjis_paths_are_unchanged() {
        // Pure SJIS text keeps its byte count and code-unit ordering.
        let a = sjis("亜唖娃阿");
        assert_eq!(char_count(&a), 4);
        assert_eq!(normalize_for_native(&a), a);
        assert_eq!(slice_units(&a, 1, 2), sjis("唖娃"));
        // Pure ASCII keeps one unit per byte.
        assert_eq!(char_units(b"test").len(), 4);
        // SJIS comparison order matches raw code-unit comparison.
        let b = sjis("亜唖娃阿");
        assert_eq!(compare(&a, &b, true), 0);
        assert_eq!(compare(&sjis("亜"), &sjis("阿"), true), -1);
    }

    #[test]
    fn string_case_switch_controls_multibyte_folding_and_order() {
        // LatinFullwidth folds ASCII and full-width Latin only.
        for case in [StringCase::Cp932, StringCase::LatinFullwidth] {
            assert_eq!(fold_with_case("ABCＡＢＣ", case), "abcａｂｃ");
            assert_eq!(uppercase_with_case("abcａｂｃ", case), "ABCＡＢＣ");
        }
        // CP932 multibyte tables (Greek/Cyrillic) are legacy-only.
        assert_eq!(fold_with_case("ΑΒΓЁЯ", StringCase::Cp932), "αβγёя");
        assert_eq!(fold_with_case("ΑΒΓЁЯ", StringCase::LatinFullwidth), "ΑΒΓЁЯ");
        assert_eq!(
            uppercase_with_case("αβγёя", StringCase::Cp932),
            "ΑΒΓЁЯ"
        );
        assert_eq!(
            uppercase_with_case("αβγёя", StringCase::LatinFullwidth),
            "αβγёя"
        );
        assert_eq!(
            fold_bytes_with_case(&sjis("ΑΣ"), StringCase::LatinFullwidth),
            sjis("ΑΣ")
        );
        assert_eq!(
            fold_bytes_with_case(&sjis("ΑΣ"), StringCase::Cp932),
            sjis("ασ")
        );

        // Case-insensitive Greek equality holds only for CP932 folding.
        assert_eq!(compare_with_case(&sjis("Α"), &sjis("α"), false, StringCase::Cp932), 0);
        assert_ne!(
            compare_with_case(&sjis("Α"), &sjis("α"), false, StringCase::LatinFullwidth),
            0
        );
        // Half-width katakana vs two-byte kanji: CP932 compares code units,
        // LatinFullwidth compares native CP932 bytes.
        assert_eq!(
            compare_with_case(&sjis("ｱ"), &sjis("あ"), true, StringCase::Cp932),
            -1
        );
        assert_eq!(
            compare_with_case(&sjis("ｱ"), &sjis("あ"), true, StringCase::LatinFullwidth),
            1
        );
        // `$strmatch` and `$crc32str` folding follow the same switch.
        assert!(wildcard_match_with_case(
            &sjis("Αx"),
            &sjis("α*"),
            StringCase::Cp932
        ));
        assert!(!wildcard_match_with_case(
            &sjis("Αx"),
            &sjis("α*"),
            StringCase::LatinFullwidth
        ));
        assert_eq!(
            crc32_folded_with_case(&sjis("Α"), StringCase::Cp932),
            crc32_folded_with_case(&sjis("α"), StringCase::Cp932)
        );
        assert_ne!(
            crc32_folded_with_case(&sjis("Α"), StringCase::LatinFullwidth),
            crc32_folded_with_case(&sjis("α"), StringCase::LatinFullwidth)
        );
    }

    #[test]
    fn strstr_options_follow_emulator_empty_and_case_rules() {
        let hay = sjis("ＡＢＣあ");
        // Default legacy folding: case-insensitive lookup.
        assert_eq!(
            find_with_options(&sjis("ABC"), b"bc", false, true, StringCase::Cp932),
            1
        );
        assert_eq!(
            find_with_options(&sjis("ABC"), b"bc", true, true, StringCase::Cp932),
            -1
        );
        // Empty haystack is absent only when the switch is set.
        assert_eq!(
            find_with_options(b"", b"", false, true, StringCase::Cp932),
            -1
        );
        assert_eq!(
            find_with_options(b"", b"", false, false, StringCase::Cp932),
            0
        );
        assert_eq!(
            find_with_options(b"", b"a", false, false, StringCase::Cp932),
            -1
        );
        // Empty needle in a non-empty haystack matches at zero either way.
        assert_eq!(
            find_with_options(hay.as_slice(), b"", false, true, StringCase::Cp932),
            0
        );
        assert_eq!(
            find_with_options(hay.as_slice(), b"", true, true, StringCase::Cp932),
            0
        );
        // Greek case folding depends on string_case.
        assert_eq!(
            find_with_options(&sjis("ΑΒΓ"), &sjis("βγ"), false, true, StringCase::Cp932),
            1
        );
        assert_eq!(
            find_with_options(
                &sjis("ΑΒΓ"),
                &sjis("βγ"),
                false,
                true,
                StringCase::LatinFullwidth
            ),
            -1
        );
    }

    #[test]
    fn atoi_modes_match_emulator_overflow_semantics() {
        use IntegerParse::{Saturate32, Wrap32};
        let wrap = [
            ("", 0),
            ("  42", 42),
            (" -123x", -123),
            ("abc", 0),
            ("+2147483648", i32::MIN),
            ("-2147483649", i32::MAX),
            ("4294967297", 1),
            ("9999999999999999999999", -1_304_428_545),
            ("-9999999999999999999999", 1_304_428_545),
            ("2147483647", i32::MAX),
            ("-2147483648", i32::MIN),
        ];
        let saturate = [
            ("", 0),
            ("  42", 42),
            (" -123x", -123),
            ("abc", 0),
            ("+2147483648", i32::MAX),
            ("-2147483649", i32::MIN),
            ("4294967297", i32::MAX),
            ("9999999999999999999999", i32::MAX),
            ("-9999999999999999999999", i32::MIN),
            ("2147483647", i32::MAX),
            ("-2147483648", i32::MIN),
        ];
        for (text, expected) in wrap {
            assert_eq!(
                parse_atoi_with_mode(text.as_bytes(), Wrap32),
                expected,
                "wrap {text:?}"
            );
        }
        for (text, expected) in saturate {
            assert_eq!(
                parse_atoi_with_mode(text.as_bytes(), Saturate32),
                expected,
                "saturate {text:?}"
            );
        }
    }
}
