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
    let terminated = left_end < left.len() || right_end < right.len();
    let mut result = Vec::with_capacity(left_end + right_end + usize::from(terminated));
    result.extend_from_slice(&left[..left_end]);
    result.extend_from_slice(&right[..right_end]);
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
}
