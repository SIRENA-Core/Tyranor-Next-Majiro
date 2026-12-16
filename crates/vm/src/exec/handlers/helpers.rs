use crate::controls::StringCase;
use crate::value::Value;
use std::rc::Rc;
#[derive(Clone, Copy)]
pub(super) struct InnerArgs<'a> {
    values: &'a [Value],
    len: usize,
}
impl<'a> InnerArgs<'a> {
    pub(super) fn new(values: &'a [Value], declared_count: usize) -> Self {
        Self {
            values,
            len: declared_count.min(values.len()),
        }
    }
    pub(super) fn len(self) -> usize {
        self.len
    }
    pub(super) fn top(self, n: usize) -> Option<&'a Value> {
        (n < self.len).then(|| self.values.get(self.len - 1 - n)).flatten()
    }
    pub(super) fn int(self, n: usize) -> Option<i32> {
        self.top(n).and_then(Value::as_int)
    }
    pub(super) fn int_or(self, n: usize, default: i32) -> i32 {
        self.int(n).unwrap_or(default)
    }
    pub(super) fn bytes(self, n: usize) -> Option<&'a [u8]> {
        self.top(n).and_then(Value::as_str_bytes)
    }
    pub(super) fn bytes_or_empty(self, n: usize) -> &'a [u8] {
        self.bytes(n).unwrap_or(&[])
    }
    pub(super) fn cstr(self, n: usize) -> &'a [u8] {
        let bytes = self.bytes_or_empty(n);
        bytes.split(|&byte| byte == 0).next().unwrap_or(bytes)
    }
}
/// Case-insensitive string comparison shared by the VM string compare opcodes
/// and `$stricmp`: the emulator's `string_ops.compare` (folded display text,
/// CP932 character-code order, UTF-8 fallback for unencodable text) following
/// the profile `string_case` switch.
pub(crate) fn sjis_mbsicmp(a: &[u8], b: &[u8], case: StringCase) -> i32 {
    crate::strings::compare_with_case(a, b, false, case)
}
pub(crate) fn c_string_concat(left: &[u8], right: &[u8]) -> Vec<u8> {
    let left_end = left.iter().position(|&byte| byte == 0).unwrap_or(left.len());
    let right_end = right.iter().position(|&byte| byte == 0).unwrap_or(right.len());
    let l = &left[..left_end];
    let r = &right[..right_end];
    let terminated = left_end < left.len() || right_end < right.len();
    // 一侧为合法非 ASCII UTF-8（本地化译文）、另一侧为原生 Shift-JIS（非合法 UTF-8，
    // 如脚本拼接全角空格 0x81 0x40）时，将原生 Shift-JIS 侧解码为 UTF-8 后拼接，
    // 避免产生混合字节流；两侧均为 Shift-JIS 或同编码时原样字节拼接。
    let l_utf8 = !l.is_ascii() && std::str::from_utf8(l).is_ok();
    let r_utf8 = !r.is_ascii() && std::str::from_utf8(r).is_ok();
    let mut result = Vec::with_capacity(left_end + right_end + usize::from(terminated));
    if l_utf8 && std::str::from_utf8(r).is_err() {
        let (decoded_r, _, _) = encoding_rs::SHIFT_JIS.decode(r);
        result.extend_from_slice(l);
        result.extend_from_slice(decoded_r.as_bytes());
    } else if r_utf8 && std::str::from_utf8(l).is_err() {
        let (decoded_l, _, _) = encoding_rs::SHIFT_JIS.decode(l);
        result.extend_from_slice(decoded_l.as_bytes());
        result.extend_from_slice(r);
    } else {
        result.extend_from_slice(l);
        result.extend_from_slice(r);
    }
    if terminated {
        result.push(0);
    }
    result
}
#[inline]
pub(crate) fn cur_f(v: &Value) -> f64 {
    match v.type_tag {
        crate::value::TAG_FLOAT => f32::from_bits(v.bits) as f64,
        _ => v.bits as i32 as f64,
    }
}
pub(crate) fn write_array_cell_inner(
    data: &mut Option<Rc<crate::value::ValueData>>,
    linear: usize,
    v: Value,
) {
    if let Some(rc) = data {
        match Rc::make_mut(rc) {
            crate::value::ValueData::IntArray { cells, .. } => {
                if linear >= cells.len() {
                    cells.resize(linear + 1, Value::null());
                }
                cells[linear] = v;
            }
            crate::value::ValueData::StringArray { cells, .. } => {
                if linear >= cells.len() {
                    cells.resize(linear + 1, Value::string(vec![0]));
                }
                cells[linear] = v;
            }
            crate::value::ValueData::Str(_) => {}
        }
    }
}
pub(crate) fn values_compare(a: &Value, b: &Value, case: StringCase) -> i32 {
    use crate::value::{TAG_FLOAT, TAG_INT, TAG_STRING};
    match a.type_tag {
        TAG_INT => (a.bits as i32).wrapping_sub(b.bits as i32),
        TAG_FLOAT => {
            let af = f32::from_bits(a.bits) as f64;
            let bf = f32::from_bits(b.bits) as f64;
            if af < bf { -1 } else if af > bf { 1 } else { 0 }
        }
        TAG_STRING => {
            let ab = a.as_str_bytes().unwrap_or(&[]);
            let bb = b.as_str_bytes().unwrap_or(&[]);
            sjis_mbsicmp(ab, bb, case)
        }
        _ => 0,
    }
}
pub(crate) fn values_not_equal(a: &Value, b: &Value, case: StringCase) -> bool {
    use crate::value::{TAG_FLOAT, TAG_INT, TAG_STRING};
    match a.type_tag {
        TAG_INT => a.bits != b.bits,
        TAG_FLOAT => f32::from_bits(a.bits) != f32::from_bits(b.bits),
        TAG_STRING => {
            let ab = a.as_str_bytes().unwrap_or(&[]);
            let bb = b.as_str_bytes().unwrap_or(&[]);
            sjis_mbsicmp(ab, bb, case) != 0
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::encode_cp932_strict;
    use crate::value::Value;

    fn sjis(text: &str) -> Vec<u8> {
        encode_cp932_strict(text).expect("cp932")
    }

    #[test]
    fn values_compare_follows_string_case() {
        let a = Value::string(sjis("Α"));
        let b = Value::string(sjis("α"));
        assert_eq!(values_compare(&a, &b, StringCase::Cp932), 0);
        assert!(!values_not_equal(&a, &b, StringCase::Cp932));
        assert_ne!(values_compare(&a, &b, StringCase::LatinFullwidth), 0);
        assert!(values_not_equal(&a, &b, StringCase::LatinFullwidth));
        let kana = Value::string(sjis("ｱ"));
        let kanji = Value::string(sjis("あ"));
        assert!(values_compare(&kana, &kanji, StringCase::Cp932) < 0);
        assert!(values_compare(&kana, &kanji, StringCase::LatinFullwidth) > 0);
    }

    #[test]
    fn c_string_concat_normalizes_utf8_with_cp932_and_preserves_pure_sjis() {
        // UTF-8 译文 + 原生 Shift-JIS 全角空格（0x81 0x40）应统一为纯 UTF-8
        let name = "甲乙\0".as_bytes();
        let pad = &[0x81, 0x40, 0x00];
        let combined = c_string_concat(name, pad);
        assert_eq!(combined, "甲乙\u{3000}\0".as_bytes());
        // 再拼接 UTF-8 正文仍为纯 UTF-8
        let desc = c_string_concat(&combined, "「测试语句」\0".as_bytes());
        assert_eq!(desc, "甲乙\u{3000}「测试语句」\0".as_bytes());

        // 反向：原生 Shift-JIS 前缀 + UTF-8 译文
        let rev = c_string_concat(&[0x81, 0x75, 0x00], "测试\0".as_bytes());
        assert_eq!(rev, "「测试\0".as_bytes());

        // 反例：含易与 UTF-8 多字节重叠字节（如 0xEA 0xA1 0x82）的纯 Shift-JIS 拼接必须原样保留
        let sjis_left = &[0xEA, 0xA1, 0x82, 0xA0, 0x00]; // 遙あ (CP932)
        let sjis_right = &[0x82, 0xA2, 0x00]; // い (CP932)
        let pure_sjis = c_string_concat(sjis_left, sjis_right);
        assert_eq!(pure_sjis, vec![0xEA, 0xA1, 0x82, 0xA0, 0x82, 0xA2, 0x00]);
    }
}
