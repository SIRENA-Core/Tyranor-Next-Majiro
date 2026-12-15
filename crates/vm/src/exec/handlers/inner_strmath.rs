use crate::exec::VmError;
use crate::host::Host;
use crate::strings;
use crate::value::{
    Scope, Value, ValueData, TAG_FIXED_INT_ARRAY, TAG_INT_ARRAY, TAG_STRING_ARRAY,
};
use super::helpers::InnerArgs;
use super::inner::InnerOutcome;
use std::rc::Rc;
// Hash routes feed the opcode diagnostic table snapshot in opcode.rs.
pub(super) const HASHES: &[u32] = &[
    0x00D696CC, 0x05EA6E4D, 0x06906970, 0x109CA5DB, 0x12877048,
    0x134D5585, 0x1F57B724, 0x25401A1F, 0x266A3C79, 0x3D053317,
    0x3FE05B39, 0x45815F6D, 0x4694366A, 0x4F62152A, 0x54EF8174,
    0x5C823701, 0x69DB4512, 0x6CFC884A, 0x6F769889, 0x8AEF9167,
    0x924EE3EB, 0x959B0A16, 0x96B07AEE, 0xAD74D9AC, 0xB0C8F550,
    0xC6282F19, 0xCB8AB2A3, 0xEE2B6D92, 0x0D389C2F, 0x160176BE,
    0x20CAEB0E, 0x3A49E325, 0x46B18379, 0x5BBAE511, 0x7FCF3C82,
    0x86294BFE, 0x8CD709F9, 0xA6AC6CCC, 0xAAB68E6D, 0xE2413EF9,
    0xFED7BFE9,
];
const MAX_ARRAY_CELLS: usize = 1_000_000;
const MAX_CHR_BYTES: usize = 2048;
impl crate::exec::Vm {
    pub(crate) fn handle_text_first_line_localized<H: Host>(
        &mut self,
        hash: u32,
        host: &mut H,
    ) -> Option<Result<InnerOutcome, VmError>> {
        if hash != 0x05EA6E4D || !self.use_localized_first_line(host) {
            return None;
        }
        let mut bytes = self.text.localized_page_accumulator.clone();
        bytes.push(0);
        self.stack.push(Value::string(bytes));
        Some(Ok(InnerOutcome::Normal))
    }
    pub(super) fn handle_inner_strmath(
        &mut self,
        hash: u32,
        count: usize,
        _has_retval: bool,
        args: &[Value],
    ) -> Option<Result<InnerOutcome, VmError>> {
        let top = |k: usize| -> usize { count.saturating_sub(1).saturating_sub(k) };
        match hash {
            0x00D696CC => {
                let csv = InnerArgs::new(args, count).cstr(0);
                let fields = strings::split_count(csv).min(i32::MAX as usize) as i32;
                self.stack.push(Value::int(fields));
                Some(Ok(InnerOutcome::Normal))
            }
            0x134D5585 => {
                if count != 0 {
                    return Some(Err(VmError::Other("dim_release signature".to_owned())));
                }
                self.stack.push(Value::string_array_empty());
                Some(Ok(InnerOutcome::Normal))
            }
            0x3A49E325 => {
                if count != 0 {
                    return Some(Err(VmError::Other("dim_release signature".to_owned())));
                }
                self.stack
                    .push(make_dim_array(ArrayElement::Int, 1, [1, 1, 1], 1));
                Some(Ok(InnerOutcome::Normal))
            }
            0xAAB68E6D | 0x20CAEB0E => {
                if count != 0 {
                    return Some(Err(VmError::Other("dim_release signature".to_owned())));
                }
                self.stack
                    .push(make_dim_array(ArrayElement::Float, 1, [1, 1, 1], 1));
                Some(Ok(InnerOutcome::Normal))
            }
            0x7FCF3C82 | 0x5BBAE511 | 0xE2413EF9 => {
                let element = match hash {
                    0x7FCF3C82 => ArrayElement::Int,
                    0x5BBAE511 => ArrayElement::String,
                    _ => ArrayElement::Float,
                };
                if count != 1 {
                    return Some(Err(dim_copy_error()));
                }
                let Some(source) = args.get(top(0)) else {
                    return Some(Err(dim_copy_error()));
                };
                match copy_dim_array(source, element) {
                    Ok(value) => self.stack.push(value),
                    Err(error) => return Some(Err(error)),
                }
                Some(Ok(InnerOutcome::Normal))
            }
            0xA6AC6CCC => {
                match create_dim_array(args, count, ArrayElement::Float) {
                    Ok(value) => self.stack.push(value),
                    Err(error) => return Some(Err(error)),
                }
                Some(Ok(InnerOutcome::Normal))
            }
            0x160176BE | 0x86294BFE => {
                let warn = hash == 0x160176BE;
                let Some(raw) = args.get(top(0)).and_then(Value::as_str_bytes) else {
                    return Some(Err(VmError::Other(
                        "string variable name required".to_owned(),
                    )));
                };
                let (scope, key) = match dynamic_variable_target(raw) {
                    Ok(target) => target,
                    Err(error) => return Some(Err(error)),
                };
                match self.read_var(scope, key, 0) {
                    None => {
                        if warn {
                            eprintln!(
                                "[STRMATH] get_variable$ missing {:?}",
                                String::from_utf8_lossy(strings::cstr(raw))
                            );
                        }
                        self.stack.push(Value::string(Vec::new()));
                    }
                    Some(value) => match value.as_str_bytes() {
                        Some(bytes) => self.stack.push(Value::string(bytes.to_vec())),
                        None => {
                            return Some(Err(VmError::Other(format!(
                                "dynamic variable is not a string: {}",
                                String::from_utf8_lossy(strings::cstr(raw))
                            ))));
                        }
                    },
                }
                Some(Ok(InnerOutcome::Normal))
            }
            0xFED7BFE9 => {
                let text = format_strdate(now_unix_seconds());
                self.stack.push(Value::string_text(&text));
                Some(Ok(InnerOutcome::Normal))
            }
            0x0D389C2F => {
                let text = format_strtime(now_unix_seconds());
                self.stack.push(Value::string_text(&text));
                Some(Ok(InnerOutcome::Normal))
            }
            0x8CD709F9 => {
                let text = format_current_time(now_unix_seconds());
                self.stack.push(Value::string_text(&text));
                Some(Ok(InnerOutcome::Normal))
            }
            0x46B18379 => {
                let value = loop {
                    let value = msvc_rand(&mut self.rng_state);
                    if value != 32767 {
                        break value;
                    }
                };
                let result = if value == 0 {
                    f32::INFINITY
                } else {
                    (32767.0_f64 / value as f64) as f32
                };
                self.stack.push(Value::float(result));
                Some(Ok(InnerOutcome::Normal))
            }
            0x4694366A => {
                let src = args.get(top(0)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                self.stack
                    .push(Value::int(
                        strings::crc32_folded_with_case(src, self.controls.string_case)
                            as i32,
                    ));
                Some(Ok(InnerOutcome::Normal))
            }
            0x45815F6D => {
                let left = args.get(top(1)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                let right = args.get(top(0)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                self.stack
                    .push(Value::int(
                        strings::compare_with_case(
                            left,
                            right,
                            false,
                            self.controls.string_case,
                        ),
                    ));
                Some(Ok(InnerOutcome::Normal))
            }
            0x5C823701 => {
                let left = args.get(top(1)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                let right = args.get(top(0)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                self.stack
                    .push(Value::int(
                        strings::compare_with_case(
                            left,
                            right,
                            true,
                            self.controls.string_case,
                        ),
                    ));
                Some(Ok(InnerOutcome::Normal))
            }
            0x4F62152A => {
                let left = args.get(top(0)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                let right = args.get(top(1)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                let matched = strings::wildcard_match_with_case(
                    left,
                    right,
                    self.controls.string_case,
                );
                self.stack.push(Value::int(if matched { -1 } else { 0 }));
                Some(Ok(InnerOutcome::Normal))
            }
            0xC6282F19 => {
                let bound = args.get(top(0)).map(|value| value.bits as i32).unwrap_or(0);
                let value = if bound == 0 {
                    0
                } else {
                    msvc_rand(&mut self.rng_state) % bound
                };
                self.stack.push(Value::int(value));
                Some(Ok(InnerOutcome::Normal))
            }
            0xEE2B6D92 | 0x12877048 => {
                const DEG_TO_RAD: f64 = f64::from_bits(0x3F91_DF46_A250_6B91);
                let degrees = args
                    .get(top(0))
                    .map(|value| f32::from_bits(value.bits))
                    .unwrap_or(0.0);
                let radians = f64::from(degrees) * DEG_TO_RAD;
                let value = if hash == 0xEE2B6D92 {
                    radians.sin()
                } else {
                    radians.cos()
                } as f32;
                self.stack.push(Value::float(value));
                Some(Ok(InnerOutcome::Normal))
            }
            0x959B0A16 => {
                let value = args
                    .get(top(0))
                    .and_then(Value::as_int)
                    .unwrap_or(0)
                    .wrapping_abs();
                self.stack.push(Value::int(value));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3D053317 => {
                let effective = count.min(args.len());
                let limit = if self.controls.minmax_arguments == 2 {
                    effective.min(2)
                } else {
                    effective
                };
                let value = (0..limit)
                    .filter_map(|k| args.get(effective - 1 - k).and_then(Value::as_int))
                    .min()
                    .unwrap_or(0);
                self.stack.push(Value::int(value));
                Some(Ok(InnerOutcome::Normal))
            }
            0xAD74D9AC => {
                let src = args.get(top(0)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                self.stack
                    .push(Value::string(
                        strings::fold_bytes_with_case(src, self.controls.string_case),
                    ));
                Some(Ok(InnerOutcome::Normal))
            }
            0x25401A1F => {
                let length = args.get(top(1)).and_then(Value::as_int).unwrap_or(0);
                let src = args.get(top(0)).and_then(Value::as_str_bytes).unwrap_or(&[]);
                self.stack.push(Value::string(strings::strright(src, length)));
                Some(Ok(InnerOutcome::Normal))
            }
            0x05EA6E4D => {
                let mut bytes = self.text.page_accumulator.clone();
                bytes.push(0);
                self.stack.push(Value::string(bytes));
                Some(Ok(InnerOutcome::Normal))
            }
            0xB0C8F550 => {
                let src = args
                    .get(top(0))
                    .and_then(|v| v.as_str_bytes())
                    .unwrap_or(&[]);
                self.stack.push(Value::int(strings::char_count(src) as i32));
                Some(Ok(InnerOutcome::Normal))
            }
            0x6CFC884A => {
                let effective = count.min(args.len());
                let limit = if self.controls.minmax_arguments == 2 {
                    effective.min(2)
                } else {
                    effective
                };
                let value = (0..limit)
                    .filter_map(|k| args.get(effective - 1 - k).and_then(Value::as_int))
                    .max()
                    .unwrap_or(0);
                eprintln!("[STRMATH] max count={} -> {}", count, value);
                self.stack.push(Value::int(value));
                Some(Ok(InnerOutcome::Normal))
            }
            0x06906970 => {
                let length = args.get(top(1)).and_then(|v| v.as_int()).unwrap_or(0);
                let src = args
                    .get(top(0))
                    .and_then(|v| v.as_str_bytes())
                    .unwrap_or(&[]);
                let result = strings::strleft(src, length);
                eprintln!(
                    "[STRMATH] str_left src={:?} len={} → {:?}",
                    String::from_utf8_lossy(src), length, String::from_utf8_lossy(&
                    result)
                );
                self.stack.push(Value::string(result));
                Some(Ok(InnerOutcome::Normal))
            }
            0x96B07AEE => {
                match create_dim_array(args, count, ArrayElement::Int) {
                    Ok(value) => self.stack.push(value),
                    Err(error) => return Some(Err(error)),
                }
                Some(Ok(InnerOutcome::Normal))
            }
            0x1F57B724 => {
                match create_dim_array(args, count, ArrayElement::String) {
                    Ok(value) => self.stack.push(value),
                    Err(error) => return Some(Err(error)),
                }
                Some(Ok(InnerOutcome::Normal))
            }
            0x8AEF9167 => {
                let src = args.get(top(0)).and_then(|v| v.as_str_bytes()).unwrap_or(&[]);
                let start = args.get(top(1)).and_then(|v| v.as_int()).unwrap_or(0);
                let length = args.get(top(2)).and_then(|v| v.as_int()).unwrap_or(0);
                let sub = strings::strmid(src, start, length);
                eprintln!(
                    "[STRMATH] str_mid src_len={} start={} len={} → {:?}", src.len(),
                    start, length, String::from_utf8_lossy(& sub)
                );
                self.stack.push(Value::string(sub));
                Some(Ok(InnerOutcome::Normal))
            }
            0x69DB4512 => {
                let needle = args.get(top(1)).and_then(|v| v.as_str_bytes()).unwrap_or(&[]);
                let haystack = args.get(top(0)).and_then(|v| v.as_str_bytes()).unwrap_or(&[]);
                let pos = strings::find_with_options(
                    haystack,
                    needle,
                    self.controls.string_search_case_sensitive,
                    self.controls.empty_search_absent,
                    self.controls.string_case,
                );
                self.stack.push(Value::int(pos));
                Some(Ok(InnerOutcome::Normal))
            }
            0x109CA5DB => {
                let s = args.get(top(0)).and_then(|v| v.as_str_bytes()).unwrap_or(&[]);
                let n = strings::parse_atoi_with_mode(s, self.controls.integer_parse);
                eprintln!(
                    "[STRMATH] str_to_int {:?} → {}", String::from_utf8_lossy(s), n
                );
                self.stack.push(Value::int(n));
                Some(Ok(InnerOutcome::Normal))
            }
            0x924EE3EB => {
                let r = clamp_byte(
                    args.get(top(0)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let g = clamp_byte(
                    args.get(top(1)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let b = clamp_byte(
                    args.get(top(2)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let color = r | (g << 8) | (b << 16);
                eprintln!(
                    "[STRMATH] color_rgb r={} g={} b={} → 0x{:06X}", r, g, b, color
                );
                self.stack.push(Value::int(color));
                Some(Ok(InnerOutcome::Normal))
            }
            0x54EF8174 => {
                let r = clamp_byte(
                    args.get(top(0)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let g = clamp_byte(
                    args.get(top(1)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let b = clamp_byte(
                    args.get(top(2)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let a = clamp_byte(
                    args.get(top(3)).and_then(|v| v.as_int()).unwrap_or(0),
                );
                let color = r | (g << 8) | (b << 16) | (a << 24);
                eprintln!(
                    "[STRMATH] color_argb r={} g={} b={} a={} → 0x{:08X}", r, g, b, a,
                    color
                );
                self.stack.push(Value::int(color));
                Some(Ok(InnerOutcome::Normal))
            }
            0x6F769889 => {
                let s = match args.get(top(0)) {
                    Some(value) if value.as_int().is_some() => {
                        value.as_int().unwrap_or(0).to_string()
                    }
                    Some(value) if value.as_float().is_some() => {
                        format!("{:.0}", value.as_float().unwrap_or(0.0))
                    }
                    _ => "0".to_owned(),
                };
                eprintln!("[STRMATH] int_to_str → {:?}", s);
                self.stack.push(Value::string(s.into_bytes()));
                Some(Ok(InnerOutcome::Normal))
            }
            0x266A3C79 => {
                let src = args.get(top(0)).and_then(|v| v.as_str_bytes()).unwrap_or(&[]);
                let out: Vec<u8> = strings::uppercase_bytes_with_case(
                    src,
                    self.controls.string_case,
                );
                eprintln!(
                    "[STRMATH] str_toupper {:?} → {:?}", String::from_utf8_lossy(src),
                    String::from_utf8_lossy(& out)
                );
                self.stack.push(Value::string(out));
                Some(Ok(InnerOutcome::Normal))
            }
            0x3FE05B39 => {
                let csv = args.get(top(0)).and_then(|v| v.as_str_bytes()).unwrap_or(&[]);
                let index = args.get(top(1)).and_then(|v| v.as_int()).unwrap_or(0);
                let field = strings::split_field(csv, index);
                eprintln!(
                    "[STRMATH] str_csv_field {:?} [{}] → {:?}",
                    String::from_utf8_lossy(csv), index, String::from_utf8_lossy(& field)
                );
                self.stack.push(Value::string(field));
                Some(Ok(InnerOutcome::Normal))
            }
            0xCB8AB2A3 => {
                let n = count.min(args.len());
                let mut raw = Vec::new();
                for k in 0..n {
                    let Some(number) = args.get(top(k)).and_then(value_integer) else {
                        return Some(Err(VmError::Other("$chr$ requires integers".to_owned())));
                    };
                    let mut value = number.rem_euclid(1i64 << 32) as u32;
                    for _ in 0..4 {
                        let byte = (value & 0xFF) as u8;
                        if byte == 0 {
                            break;
                        }
                        raw.push(byte);
                        value >>= 8;
                    }
                }
                let end = raw.iter().position(|&byte| byte == 0).unwrap_or(raw.len());
                raw.truncate(end);
                if raw.len() >= MAX_CHR_BYTES {
                    return Some(
                        Err(VmError::Other("$chr$ exceeds original string buffer".to_owned())),
                    );
                }
                self.stack.push(Value::string(raw));
                Some(Ok(InnerOutcome::Normal))
            }
            _ => None,
        }
    }
}
fn value_integer(value: &Value) -> Option<i64> {
    if let Some(int) = value.as_int() {
        return Some(i64::from(int));
    }
    value
        .as_float()
        .filter(|float| float.is_finite() && float.fract() == 0.0)
        .map(|float| float as i64)
}
#[inline]
fn clamp_byte(x: i32) -> i32 {
    x.clamp(0, 255)
}
fn msvc_rand(state: &mut u32) -> i32 {
    *state = state.wrapping_mul(214_013).wrapping_add(2_531_011);
    ((*state >> 16) & 0x7fff) as i32
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArrayElement {
    Int,
    Float,
    String,
}

fn dim_copy_error() -> VmError {
    VmError::Other("dim_copy array signature".to_owned())
}

fn dim_declared(args: &[Value], count: usize, n: usize) -> Option<&Value> {
    args.get(count.checked_sub(1 + n)?)
}

fn make_dim_array(
    element: ArrayElement,
    ndim: usize,
    dims: [u32; 3],
    total: usize,
) -> Value {
    let (type_tag, data) = match element {
        ArrayElement::Int => (
            TAG_INT_ARRAY,
            ValueData::IntArray {
                ndim: ndim as u8,
                dims,
                cells: (0..total).map(|_| Value::int(0)).collect(),
            },
        ),
        ArrayElement::Float => (
            TAG_FIXED_INT_ARRAY,
            ValueData::IntArray {
                ndim: ndim as u8,
                dims,
                cells: (0..total).map(|_| Value::float(0.0)).collect(),
            },
        ),
        ArrayElement::String => (
            TAG_STRING_ARRAY,
            ValueData::StringArray {
                dims,
                cells: (0..total).map(|_| Value::string(vec![0])).collect(),
            },
        ),
    };
    Value {
        scope: Scope::Stack,
        type_tag,
        bits: 0,
        data: Some(Rc::new(data)),
    }
}

fn create_dim_array(
    args: &[Value],
    count: usize,
    element: ArrayElement,
) -> Result<Value, VmError> {
    if !(1..=3).contains(&count) {
        return Err(VmError::Other("dim_create dimension count".to_owned()));
    }
    let mut dims = [1u32; 3];
    let mut total: u64 = 1;
    for k in 0..count {
        let Some(value) = dim_declared(args, count, k) else {
            return Err(VmError::Other("invalid array dimension".to_owned()));
        };
        let Some(n) = value_integer(value) else {
            return Err(VmError::Other("invalid array dimension".to_owned()));
        };
        let valid = match element {
            ArrayElement::Int => n > 0,
            ArrayElement::Float | ArrayElement::String => n >= 0,
        };
        if !valid {
            return Err(VmError::Other("invalid array dimension".to_owned()));
        }
        let dim = u32::try_from(n)
            .map_err(|_| VmError::Other("invalid array dimension".to_owned()))?;
        dims[count - 1 - k] = dim;
        total = total.saturating_mul(u64::from(dim));
    }
    if total > MAX_ARRAY_CELLS as u64 {
        let kind = match element {
            ArrayElement::Int => "int",
            ArrayElement::Float => "float",
            ArrayElement::String => "string",
        };
        return Err(VmError::Other(format!(
            "refusing oversized {kind} array {dims:?} ({total} cells)"
        )));
    }
    Ok(make_dim_array(element, count, dims, total as usize))
}

fn copy_dim_array(source: &Value, element: ArrayElement) -> Result<Value, VmError> {
    let expected_tag = match element {
        ArrayElement::Int => TAG_INT_ARRAY,
        ArrayElement::Float => TAG_FIXED_INT_ARRAY,
        ArrayElement::String => TAG_STRING_ARRAY,
    };
    if source.type_tag != expected_tag {
        return Err(dim_copy_error());
    }
    let Some(data) = source.data.as_deref() else {
        return Err(dim_copy_error());
    };
    let new_data = match (element, data) {
        (ArrayElement::String, ValueData::StringArray { dims, cells }) => {
            ValueData::StringArray {
                dims: *dims,
                cells: cells.clone(),
            }
        }
        (
            ArrayElement::Int | ArrayElement::Float,
            ValueData::IntArray { ndim, dims, cells },
        ) => {
            ValueData::IntArray {
                ndim: *ndim,
                dims: *dims,
                cells: cells.clone(),
            }
        }
        _ => return Err(dim_copy_error()),
    };
    Ok(Value {
        scope: Scope::Stack,
        type_tag: expected_tag,
        bits: 0,
        data: Some(Rc::new(new_data)),
    })
}

/// Emulator `variable(vm, name)`: `#`/`@`/`%` select global/local/thread
/// banks; a name without an `@` after its first character gets `@GLOBAL`
/// appended before CRC hashing.
fn dynamic_variable_target(raw: &[u8]) -> Result<(Scope, u32), VmError> {
    let raw = strings::cstr(raw);
    let display = strings::display_text(raw);
    let has_scope_suffix = display.chars().skip(1).any(|ch| ch == '@');
    let mut effective = display.clone();
    if !has_scope_suffix {
        effective.push_str("@GLOBAL");
    }
    let scope = match effective.chars().next() {
        Some('#') => Scope::Global,
        Some('@') => Scope::Local,
        Some('%') => Scope::Thread,
        _ => {
            return Err(VmError::Other(format!(
                "dynamic variable scope unsupported: {effective}"
            )));
        }
    };
    let mut native = raw.to_vec();
    if !has_scope_suffix {
        native.extend_from_slice(b"@GLOBAL");
    }
    Ok((scope, strings::hash_name(&native)))
}

fn now_unix_seconds() -> i64 {
    crate::SystemTime::now()
        .duration_since(crate::SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn civil_datetime_utc(unix_seconds: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = unix_seconds.div_euclid(86_400);
    let secs = unix_seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year_base = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_base + i64::from(month <= 2);
    let hour = (secs / 3600) as u32;
    let minute = ((secs % 3600) / 60) as u32;
    let second = (secs % 60) as u32;
    (year, month as u32, day as u32, hour, minute, second)
}

// TODO: emulator `os.date()` formats host local time; without a timezone
// source/dependency this currently formats UTC civil time.
fn format_strdate(unix_seconds: i64) -> String {
    let (year, month, day, ..) = civil_datetime_utc(unix_seconds);
    format!("{:02}/{:02}/{:02}", year.rem_euclid(100), month, day)
}

fn format_strtime(unix_seconds: i64) -> String {
    let (_, _, _, hour, minute, second) = civil_datetime_utc(unix_seconds);
    format!("{hour:02}:{minute:02}:{second:02}")
}

fn format_current_time(unix_seconds: i64) -> String {
    let (year, month, day, hour, minute, second) =
        civil_datetime_utc(unix_seconds);
    format!(
        "{:02}/{:02}/{:02} {hour:02}:{minute:02}:{second:02}",
        month,
        day,
        year.rem_euclid(100)
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::TraceHost;
    use crate::value::Value;

    fn sjis(text: &str) -> Vec<u8> {
        strings::encode_cp932_strict(text).expect("test text must be CP932")
    }
    fn text(bytes: &[u8]) -> Value {
        Value::string(bytes.to_vec())
    }
    fn call_result(hash: u32, args: &[Value]) -> Result<Value, VmError> {
        let mut vm = crate::exec::Vm::new();
        let mut code = Vec::new();
        for value in args.iter().rev() {
            if let Some(int) = value.as_int() {
                code.extend_from_slice(&0x800u16.to_le_bytes());
                code.extend_from_slice(&int.to_le_bytes());
            } else if let Some(bytes) = value.as_str_bytes() {
                code.extend_from_slice(&0x801u16.to_le_bytes());
                code.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
                code.extend_from_slice(bytes);
            } else {
                panic!("unsupported test argument");
            }
        }
        code.extend_from_slice(&0x834u16.to_le_bytes());
        code.extend_from_slice(&hash.to_le_bytes());
        code.extend_from_slice(&(args.len() as i16).to_le_bytes());
        let script = vm.load_script(code);
        vm.push_frame(script, 0, "strmath-test").unwrap();
        let mut host = TraceHost;
        for _ in 0..=args.len() {
            vm.step(&mut host)?;
        }
        Ok(vm.stack.peek().cloned().expect("result on stack"))
    }
    fn call(hash: u32, args: &[Value]) -> Value {
        call_result(hash, args).unwrap()
    }

    #[test]
    fn strlen_and_slices_count_display_units() {
        let mixed = [sjis("あいう"), "中文abc".as_bytes().to_vec()].concat();
        assert_eq!(call(0xB0C8F550, &[text(&mixed)]).as_int(), Some(8));
        let utf8 = "あいうえお".as_bytes().to_vec();
        assert_eq!(call(0xB0C8F550, &[text(&utf8)]).as_int(), Some(5));
        assert_eq!(
            call(0x06906970, &[text(&mixed), Value::int(2)]).as_str_bytes(),
            Some(sjis("あい").as_slice())
        );
        assert_eq!(
            call(0x06906970, &[text(&mixed), Value::int(-3)]).as_str_bytes(),
            Some(mixed.as_slice())
        );
        assert_eq!(
            call(0x25401A1F, &[text(&mixed), Value::int(3)]).as_str_bytes(),
            Some(b"abc".as_slice())
        );
        assert_eq!(
            call(0x25401A1F, &[text(&mixed), Value::int(-1)]).as_str_bytes(),
            Some(mixed.as_slice())
        );
        assert_eq!(
            call(0x25401A1F, &[text(&utf8), Value::int(3)]).as_str_bytes(),
            Some("うえお".as_bytes())
        );
        assert_eq!(
            call(0x8AEF9167, &[text(&mixed), Value::int(2), Value::int(4)]).as_str_bytes(),
            Some([sjis("う"), "中文a".as_bytes().to_vec()].concat().as_slice())
        );
        assert_eq!(
            call(0x8AEF9167, &[text(&mixed), Value::int(-1), Value::int(3)]).as_str_bytes(),
            Some(b"".as_slice())
        );
        assert_eq!(
            call(0x8AEF9167, &[text(&mixed), Value::int(5), Value::int(-1)]).as_str_bytes(),
            Some(b"abc".as_slice())
        );
        assert_eq!(
            call(0x8AEF9167, &[text(&utf8), Value::int(1), Value::int(2)]).as_str_bytes(),
            Some("いう".as_bytes())
        );
    }

    #[test]
    fn split_and_case_syscalls() {
        let csv = "cgmode_off, cgmode_on, cgmode_push";
        assert_eq!(call(0x00D696CC, &[text(csv.as_bytes())]).as_int(), Some(3));
        assert_eq!(
            call(0x3FE05B39, &[text(csv.as_bytes()), Value::int(1)]).as_str_bytes(),
            Some(b"cgmode_on".as_slice())
        );
        assert_eq!(
            call(0x3FE05B39, &[text(b"A,B"), Value::int(-1)]).as_str_bytes(),
            Some(b"".as_slice())
        );
        assert_eq!(
            call(0x3FE05B39, &[text("甲, 乙 ,\"丙\"".as_bytes()), Value::int(2)]).as_str_bytes(),
            Some("丙".as_bytes())
        );
        assert_eq!(
            call(0x00D696CC, &[text("甲,乙,丙".as_bytes())]).as_int(),
            Some(3)
        );
        assert_eq!(
            call(0x266A3C79, &[text(&sjis("Ａbc"))]).as_str_bytes(),
            Some(sjis("ＡBC").as_slice())
        );
        assert_eq!(
            call(0xAD74D9AC, &[text(&sjis("Ａbc"))]).as_str_bytes(),
            Some(sjis("ａbc").as_slice())
        );
        assert_eq!(
            call(0xAD74D9AC, &[text(&sjis("ΑΣ"))]).as_str_bytes(),
            Some(sjis("ασ").as_slice())
        );
    }

    #[test]
    fn compare_syscalls_match_emulator_direction() {
        // $stricmp(a, b) compares argument two against argument one.
        assert_eq!(
            call(0x45815F6D, &[text(b"a"), text(b"b")]).as_int(),
            Some(1)
        );
        assert_eq!(
            call(0x45815F6D, &[text(b"B"), text(b"a")]).as_int(),
            Some(-1)
        );
        assert_eq!(call(0x45815F6D, &[text(b"ABC"), text(b"abc")]).as_int(), Some(0));
        assert_eq!(
            call(0x45815F6D, &[text(&sjis("Ａ")), text("ａ".as_bytes())]).as_int(),
            Some(0)
        );
        // $strcmp is the case-sensitive variant.
        assert_eq!(
            call(0x5C823701, &[text(b"a"), text(b"A")]).as_int(),
            Some(-1)
        );
        assert_eq!(
            call(0x5C823701, &[text(&sjis("あ")), text("あ".as_bytes())]).as_int(),
            Some(0)
        );
        // compare() is called with argument two first, so a<b yields +1.
        assert_eq!(
            call(0x5C823701, &[text("译A".as_bytes()), text("译B".as_bytes())]).as_int(),
            Some(1)
        );
    }

    #[test]
    fn strstr_strmatch_and_hash_syscalls() {
        let haystack = sjis("あいうえお");
        assert_eq!(
            call(0x69DB4512, &[text(&haystack), text("うえ".as_bytes())]).as_int(),
            Some(2)
        );
        assert_eq!(
            call(0x69DB4512, &[text(&haystack), text(&sjis("か"))]).as_int(),
            Some(-1)
        );
        assert_eq!(
            call(0x4F62152A, &[text(&sjis("SANA_B2A")), text(&sjis("sana_*"))]).as_int(),
            Some(-1)
        );
        assert_eq!(
            call(0x4F62152A, &[text(b"ab?d"), text(b"abcd")]).as_int(),
            Some(-1)
        );
        assert_eq!(
            call(0x4F62152A, &[text(b"ab?"), text(b"ab")]).as_int(),
            Some(0)
        );
        let sjis_crc = call(0x4694366A, &[text(&sjis("あいうABC"))]).as_int().unwrap();
        let utf8_crc = call(0x4694366A, &[text("あいうABC".as_bytes())]).as_int().unwrap();
        assert_eq!(sjis_crc, utf8_crc);
        assert_eq!(
            sjis_crc,
            formats::crypto::crc32(&sjis("あいうabc")) as i32
        );
    }

    #[test]
    fn chr_syscall_builds_native_bytes() {
        assert_eq!(
            call(0xCB8AB2A3, &[Value::int(0x82), Value::int(0xA0)]).as_str_bytes(),
            Some(sjis("あ").as_slice())
        );
        // Each argument contributes little-endian bytes until its first zero.
        assert_eq!(
            call(0xCB8AB2A3, &[Value::int(0x82A0)]).as_str_bytes(),
            Some([0xA0, 0x82].as_slice())
        );
        assert_eq!(
            call(0xCB8AB2A3, &[Value::int(0x100), Value::int(0x41)]).as_str_bytes(),
            Some(b"A".as_slice())
        );
        assert_eq!(call(0xCB8AB2A3, &[Value::int(0)]).as_str_bytes(), Some(b"".as_slice()));
        assert!(matches!(
            call_result(0xCB8AB2A3, &[text(b"x")]),
            Err(VmError::Other(_))
        ));
    }

    fn call_direct(
        vm: &mut crate::exec::Vm,
        hash: u32,
        declared: &[Value],
    ) -> Result<Value, VmError> {
        let count = declared.len();
        let base = vm.stack.len();
        let stack_order: Vec<Value> = declared.iter().rev().cloned().collect();
        for value in &stack_order {
            vm.stack.push(value.clone());
        }
        let outcome = vm.handle_inner_strmath(hash, count, false, &stack_order);
        let result = match outcome {
            Some(Ok(InnerOutcome::Normal)) => {
                vm.stack.peek().cloned().ok_or(VmError::StackUnderflow)
            }
            Some(Ok(other)) => panic!("unexpected inner outcome {other:?}"),
            Some(Err(error)) => Err(error),
            None => panic!("hash 0x{hash:08X} not handled"),
        };
        vm.stack.truncate(base);
        result
    }

    fn array_cells(value: &Value) -> &[Value] {
        match value.data.as_deref() {
            Some(ValueData::IntArray { cells, .. }) => cells,
            Some(ValueData::StringArray { cells, .. }) => cells,
            other => panic!("not an array: {other:?}"),
        }
    }

    fn array_dims(value: &Value) -> [u32; 3] {
        match value.data.as_deref() {
            Some(ValueData::IntArray { dims, .. }) => *dims,
            Some(ValueData::StringArray { dims, .. }) => *dims,
            other => panic!("not an array: {other:?}"),
        }
    }

    #[test]
    fn dim_family_creates_copies_and_releases_typed_arrays() {
        let mut vm = crate::exec::Vm::new();
        let created = call_direct(&mut vm, 0x96B07AEE, &[Value::int(2), Value::int(3)])
            .unwrap();
        assert_eq!(created.type_tag, TAG_INT_ARRAY);
        assert_eq!(array_dims(&created), [3, 2, 1]);
        assert_eq!(array_cells(&created).len(), 6);
        assert!(array_cells(&created).iter().all(|cell| cell.as_int() == Some(0)));
        assert!(call_direct(&mut vm, 0x96B07AEE, &[Value::int(0)]).is_err());
        assert!(call_direct(&mut vm, 0x96B07AEE, &[]).is_err());
        assert!(call_direct(
            &mut vm,
            0x96B07AEE,
            &[Value::int(1), Value::int(1), Value::int(1), Value::int(1)]
        )
        .is_err());

        let floats = call_direct(&mut vm, 0xA6AC6CCC, &[Value::int(2), Value::int(3)])
            .unwrap();
        assert_eq!(floats.type_tag, TAG_FIXED_INT_ARRAY);
        assert_eq!(array_dims(&floats), [3, 2, 1]);
        assert_eq!(array_cells(&floats).len(), 6);
        assert!(array_cells(&floats).iter().all(|cell| cell.as_float() == Some(0.0)));
        assert!(call_direct(&mut vm, 0xA6AC6CCC, &[Value::int(-1)]).is_err());

        // String/float creation allows zero dimensions.
        let strings = call_direct(&mut vm, 0x1F57B724, &[Value::int(0)]).unwrap();
        assert_eq!(strings.type_tag, TAG_STRING_ARRAY);
        assert_eq!(array_dims(&strings), [0, 1, 1]);
        assert!(array_cells(&strings).is_empty());
        let zero_float = call_direct(&mut vm, 0xA6AC6CCC, &[Value::int(2), Value::int(0)])
            .unwrap();
        assert_eq!(zero_float.type_tag, TAG_FIXED_INT_ARRAY);
        assert_eq!(array_dims(&zero_float), [0, 2, 1]);
        assert!(array_cells(&zero_float).is_empty());

        // Copy duplicates contents into a distinct array object.
        let copy = call_direct(&mut vm, 0x7FCF3C82, &[created.clone()]).unwrap();
        assert_eq!(copy.type_tag, TAG_INT_ARRAY);
        assert_eq!(array_dims(&copy), [3, 2, 1]);
        assert!(!Rc::ptr_eq(
            created.data.as_ref().unwrap(),
            copy.data.as_ref().unwrap()
        ));
        let mut copy_mut = copy.clone();
        {
            let data = copy_mut.data.as_mut().unwrap();
            if let ValueData::IntArray { cells, .. } = Rc::make_mut(data) {
                cells[0] = Value::int(77);
            }
        }
        assert_eq!(array_cells(&created)[0].as_int(), Some(0));
        assert_eq!(array_cells(&copy)[0].as_int(), Some(0));

        let string_copy = call_direct(&mut vm, 0x5BBAE511, &[strings.clone()]).unwrap();
        assert_eq!(string_copy.type_tag, TAG_STRING_ARRAY);
        let float_copy = call_direct(&mut vm, 0xE2413EF9, &[floats.clone()]).unwrap();
        assert_eq!(float_copy.type_tag, TAG_FIXED_INT_ARRAY);
        assert_eq!(array_cells(&float_copy).len(), 6);
        assert!(!Rc::ptr_eq(
            floats.data.as_ref().unwrap(),
            float_copy.data.as_ref().unwrap()
        ));

        assert!(call_direct(&mut vm, 0x7FCF3C82, &[strings.clone()]).is_err());
        assert!(call_direct(&mut vm, 0xE2413EF9, &[created.clone()]).is_err());
        assert!(call_direct(&mut vm, 0x5BBAE511, &[created.clone()]).is_err());
        assert!(call_direct(
            &mut vm,
            0x7FCF3C82,
            &[created.clone(), created.clone()]
        )
        .is_err());

        // Release returns a fresh default one-element array of the same type.
        let released_int = call_direct(&mut vm, 0x3A49E325, &[]).unwrap();
        assert_eq!(released_int.type_tag, TAG_INT_ARRAY);
        assert_eq!(array_dims(&released_int), [1, 1, 1]);
        assert_eq!(array_cells(&released_int).len(), 1);
        assert_eq!(array_cells(&released_int)[0].as_int(), Some(0));
        let released_float = call_direct(&mut vm, 0xAAB68E6D, &[]).unwrap();
        assert_eq!(released_float.type_tag, TAG_FIXED_INT_ARRAY);
        assert_eq!(array_dims(&released_float), [1, 1, 1]);
        assert_eq!(array_cells(&released_float)[0].as_float(), Some(0.0));
        let released_string = call_direct(&mut vm, 0x134D5585, &[]).unwrap();
        assert_eq!(released_string.type_tag, TAG_STRING_ARRAY);
        assert_eq!(array_dims(&released_string), [1, 1, 1]);
        assert_eq!(array_cells(&released_string).len(), 1);
        assert!(call_direct(&mut vm, 0x3A49E325, &[Value::int(1)]).is_err());
        assert!(call_direct(&mut vm, 0xAAB68E6D, &[Value::int(1)]).is_err());
    }

    #[test]
    fn get_variable_reads_scoped_dynamic_names() {
        let mut vm = crate::exec::Vm::new();
        let global_key = strings::hash_name(b"#score@GLOBAL");
        vm.write_var(Scope::Global, global_key, 0, Value::string(b"42".to_vec()));
        assert_eq!(
            call_direct(&mut vm, 0x160176BE, &[text(b"#score")])
                .unwrap()
                .as_str_bytes(),
            Some(b"42".as_slice())
        );
        assert_eq!(
            call_direct(&mut vm, 0x86294BFE, &[text(b"#score@GLOBAL")])
                .unwrap()
                .as_str_bytes(),
            Some(b"42".as_slice())
        );
        let local_key = strings::hash_name(b"@flag@GLOBAL");
        vm.write_var(Scope::Local, local_key, 0, Value::string(b"yes".to_vec()));
        assert_eq!(
            call_direct(&mut vm, 0x160176BE, &[text(b"@flag")])
                .unwrap()
                .as_str_bytes(),
            Some(b"yes".as_slice())
        );
        let thread_key = strings::hash_name(b"%tmp@GLOBAL");
        vm.write_var(Scope::Thread, thread_key, 0, Value::string(b"th".to_vec()));
        assert_eq!(
            call_direct(&mut vm, 0x86294BFE, &[text(b"%tmp")])
                .unwrap()
                .as_str_bytes(),
            Some(b"th".as_slice())
        );
        // Missing variables return empty string for both warn variants.
        for hash in [0x160176BE, 0x86294BFE] {
            let missing = call_direct(&mut vm, hash, &[text(b"#missing")]).unwrap();
            assert_eq!(missing.as_str_bytes(), Some(b"".as_slice()));
        }
        // Empty name resolves to Local "@GLOBAL" like the emulator.
        let empty_key = strings::hash_name(b"@GLOBAL");
        vm.write_var(Scope::Local, empty_key, 0, Value::string(b"e".to_vec()));
        assert_eq!(
            call_direct(&mut vm, 0x160176BE, &[text(b"")]).unwrap().as_str_bytes(),
            Some(b"e".as_slice())
        );
        // Unsupported scope, non-string name and non-string value errors.
        assert!(call_direct(&mut vm, 0x160176BE, &[text(b"plain")]).is_err());
        assert!(call_direct(&mut vm, 0x160176BE, &[Value::int(1)]).is_err());
        let int_key = strings::hash_name(b"#count@GLOBAL");
        vm.write_var(Scope::Global, int_key, 0, Value::int(7));
        assert!(call_direct(&mut vm, 0x86294BFE, &[text(b"#count")]).is_err());
    }

    #[test]
    fn date_time_syscalls_format_like_emulator() {
        assert_eq!(civil_datetime_utc(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(civil_datetime_utc(946_684_800), (2000, 1, 1, 0, 0, 0));
        assert_eq!(
            civil_datetime_utc(1_700_000_000),
            (2023, 11, 14, 22, 13, 20)
        );
        assert_eq!(civil_datetime_utc(1_709_164_800), (2024, 2, 29, 0, 0, 0));
        assert_eq!(format_strdate(1_700_000_000), "23/11/14");
        assert_eq!(format_strtime(1_700_000_000), "22:13:20");
        assert_eq!(format_current_time(1_700_000_000), "11/14/23 22:13:20");

        let mut vm = crate::exec::Vm::new();
        let date = call_direct(&mut vm, 0xFED7BFE9, &[]).unwrap();
        let date = String::from_utf8(date.as_str_bytes().unwrap().to_vec()).unwrap();
        assert_eq!(date.len(), 8);
        assert!(date.bytes().enumerate().all(|(index, byte)| {
            if index == 2 || index == 5 {
                byte == b'/'
            } else {
                byte.is_ascii_digit()
            }
        }));
        let time = call_direct(&mut vm, 0x0D389C2F, &[]).unwrap();
        let time = String::from_utf8(time.as_str_bytes().unwrap().to_vec()).unwrap();
        assert_eq!(time.len(), 8);
        assert!(time.bytes().enumerate().all(|(index, byte)| {
            if index == 2 || index == 5 {
                byte == b':'
            } else {
                byte.is_ascii_digit()
            }
        }));
        let current = call_direct(&mut vm, 0x8CD709F9, &[]).unwrap();
        let current =
            String::from_utf8(current.as_str_bytes().unwrap().to_vec()).unwrap();
        assert_eq!(current.len(), 17);
        let bytes = current.as_bytes();
        assert_eq!(bytes[2], b'/');
        assert_eq!(bytes[5], b'/');
        assert_eq!(bytes[8], b' ');
        assert_eq!(bytes[11], b':');
        assert_eq!(bytes[14], b':');
        assert!(bytes.iter().enumerate().all(|(index, &byte)| {
            matches!(index, 2 | 5 | 8 | 11 | 14) || byte.is_ascii_digit()
        }));
    }

    #[test]
    fn rand_bang_uses_shared_crt_stream_and_rejects_32767() {
        let mut vm = crate::exec::Vm::new();
        assert_eq!(vm.rng_state, 1);
        let first = call_direct(&mut vm, 0x46B18379, &[]).unwrap();
        assert_eq!(first.as_float(), Some(32767.0f32 / 41.0f32));
        assert_eq!(first.as_float().unwrap().to_bits(), 0x4447_CC7D);
        assert_eq!(vm.rng_state, 2_745_024);

        // $rand shares the stream and advances it.
        let next = call_direct(&mut vm, 0xC6282F19, &[Value::int(100)]).unwrap();
        assert_eq!(next.as_int(), Some(67));
        assert_eq!(vm.rng_state, 3_357_800_067);
        let before = vm.rng_state;
        let zero = call_direct(&mut vm, 0xC6282F19, &[Value::int(0)]).unwrap();
        assert_eq!(zero.as_int(), Some(0));
        assert_eq!(vm.rng_state, before);

        // State whose next draw is 32767 is skipped.
        vm.rng_state = 4_028_364_353;
        let skipped = call_direct(&mut vm, 0x46B18379, &[]).unwrap();
        assert_eq!(skipped.as_float(), Some(32767.0f32 / 15401.0f32));
        assert_eq!(vm.rng_state, 1_009_360_579);

        // A zero draw yields +INFINITY.
        vm.rng_state = 0xA170_F641;
        let infinite = call_direct(&mut vm, 0x46B18379, &[]).unwrap();
        assert_eq!(infinite.as_float(), Some(f32::INFINITY));
        assert_eq!(vm.rng_state, 0);
    }

    #[test]
    fn atoi_respects_integer_parse_control() {
        use crate::controls::{IntegerParse, VmControls};
        let mut vm = crate::exec::Vm::new();
        assert_eq!(
            call_direct(&mut vm, 0x109CA5DB, &[text(b"2147483648")])
                .unwrap()
                .as_int(),
            Some(i32::MIN)
        );
        assert_eq!(
            call_direct(&mut vm, 0x109CA5DB, &[text(b"-2147483649")])
                .unwrap()
                .as_int(),
            Some(i32::MAX)
        );
        assert_eq!(
            call_direct(&mut vm, 0x109CA5DB, &[text(b"4294967297")])
                .unwrap()
                .as_int(),
            Some(1)
        );
        vm.set_controls(VmControls {
            integer_parse: IntegerParse::Saturate32,
            ..VmControls::default()
        });
        assert_eq!(
            call_direct(&mut vm, 0x109CA5DB, &[text(b"2147483648")])
                .unwrap()
                .as_int(),
            Some(i32::MAX)
        );
        assert_eq!(
            call_direct(&mut vm, 0x109CA5DB, &[text(b"-2147483649")])
                .unwrap()
                .as_int(),
            Some(i32::MIN)
        );
    }

    #[test]
    fn string_syscalls_follow_vm_controls() {
        use crate::controls::{StringCase, VmControls};
        let mut vm = crate::exec::Vm::new();
        // Legacy defaults: folded search, empty haystack absent.
        assert_eq!(
            call_direct(&mut vm, 0x69DB4512, &[text(b"ABC"), text(b"bc")])
                .unwrap()
                .as_int(),
            Some(1)
        );
        assert_eq!(
            call_direct(&mut vm, 0x69DB4512, &[text(b""), text(b"")])
                .unwrap()
                .as_int(),
            Some(-1)
        );
        assert_eq!(
            call_direct(&mut vm, 0x69DB4512, &[text(b"ABC"), text(b"")])
                .unwrap()
                .as_int(),
            Some(0)
        );
        vm.set_controls(VmControls {
            string_search_case_sensitive: true,
            ..VmControls::default()
        });
        assert_eq!(
            call_direct(&mut vm, 0x69DB4512, &[text(b"ABC"), text(b"bc")])
                .unwrap()
                .as_int(),
            Some(-1)
        );
        assert_eq!(
            call_direct(&mut vm, 0x69DB4512, &[text(b"ABC"), text(b"BC")])
                .unwrap()
                .as_int(),
            Some(1)
        );
        vm.set_controls(VmControls {
            string_search_case_sensitive: true,
            empty_search_absent: false,
            ..VmControls::default()
        });
        assert_eq!(
            call_direct(&mut vm, 0x69DB4512, &[text(b""), text(b"")])
                .unwrap()
                .as_int(),
            Some(0)
        );

        // CP932 folding applies the Greek table; LatinFullwidth does not.
        vm.set_controls(VmControls::default());
        assert_eq!(
            call_direct(&mut vm, 0x45815F6D, &[text(&sjis("Α")), text(&sjis("α"))])
                .unwrap()
                .as_int(),
            Some(0)
        );
        assert_eq!(
            call_direct(&mut vm, 0xAD74D9AC, &[text(&sjis("ΑΣ"))])
                .unwrap()
                .as_str_bytes(),
            Some(sjis("ασ").as_slice())
        );
        assert_eq!(
            call_direct(&mut vm, 0x266A3C79, &[text(&sjis("ασ"))])
                .unwrap()
                .as_str_bytes(),
            Some(sjis("ΑΣ").as_slice())
        );
        assert_eq!(
            call_direct(
                &mut vm,
                0x69DB4512,
                &[text(&sjis("ΑΒΓ")), text(&sjis("βγ"))]
            )
            .unwrap()
            .as_int(),
            Some(1)
        );
        assert_eq!(
            call_direct(
                &mut vm,
                0x4F62152A,
                &[text(&sjis("Αx")), text(&sjis("α*"))]
            )
            .unwrap()
            .as_int(),
            Some(-1)
        );
        assert_eq!(
            call_direct(&mut vm, 0x4694366A, &[text(&sjis("Α"))]).unwrap().as_int(),
            call_direct(&mut vm, 0x4694366A, &[text(&sjis("α"))]).unwrap().as_int()
        );
        // Half-width katakana orders before two-byte kana by code unit.
        assert_eq!(
            call_direct(&mut vm, 0x5C823701, &[text(&sjis("ｱ")), text(&sjis("あ"))])
                .unwrap()
                .as_int(),
            Some(1)
        );

        vm.set_controls(VmControls {
            string_case: StringCase::LatinFullwidth,
            ..VmControls::default()
        });
        assert_ne!(
            call_direct(&mut vm, 0x45815F6D, &[text(&sjis("Α")), text(&sjis("α"))])
                .unwrap()
                .as_int(),
            Some(0)
        );
        assert_eq!(
            call_direct(&mut vm, 0xAD74D9AC, &[text(&sjis("ΑΣ"))])
                .unwrap()
                .as_str_bytes(),
            Some(sjis("ΑΣ").as_slice())
        );
        assert_eq!(
            call_direct(&mut vm, 0x266A3C79, &[text(&sjis("ασ"))])
                .unwrap()
                .as_str_bytes(),
            Some(sjis("ασ").as_slice())
        );
        assert_eq!(
            call_direct(
                &mut vm,
                0x69DB4512,
                &[text(&sjis("ΑΒΓ")), text(&sjis("βγ"))]
            )
            .unwrap()
            .as_int(),
            Some(-1)
        );
        assert_eq!(
            call_direct(
                &mut vm,
                0x4F62152A,
                &[text(&sjis("Αx")), text(&sjis("α*"))]
            )
            .unwrap()
            .as_int(),
            Some(0)
        );
        assert_ne!(
            call_direct(&mut vm, 0x4694366A, &[text(&sjis("Α"))]).unwrap().as_int(),
            call_direct(&mut vm, 0x4694366A, &[text(&sjis("α"))]).unwrap().as_int()
        );
        // Byte order makes two-byte kana sort before half-width katakana.
        assert_eq!(
            call_direct(&mut vm, 0x5C823701, &[text(&sjis("ｱ")), text(&sjis("あ"))])
                .unwrap()
                .as_int(),
            Some(-1)
        );
    }

    #[test]
    fn min_max_respect_minmax_arguments_control() {
        use crate::controls::VmControls;
        let mut vm = crate::exec::Vm::new();
        // Legacy minmax_arguments == 2 only considers the first two arguments.
        assert_eq!(
            call_direct(
                &mut vm,
                0x3D053317,
                &[Value::int(9), Value::int(4), Value::int(-8)]
            )
            .unwrap()
            .as_int(),
            Some(4)
        );
        assert_eq!(
            call_direct(
                &mut vm,
                0x6CFC884A,
                &[Value::int(1), Value::int(4), Value::int(100)]
            )
            .unwrap()
            .as_int(),
            Some(4)
        );
        vm.set_controls(VmControls {
            minmax_arguments: 0,
            ..VmControls::default()
        });
        assert_eq!(
            call_direct(
                &mut vm,
                0x3D053317,
                &[Value::int(9), Value::int(4), Value::int(-8)]
            )
            .unwrap()
            .as_int(),
            Some(-8)
        );
        assert_eq!(
            call_direct(
                &mut vm,
                0x6CFC884A,
                &[Value::int(1), Value::int(4), Value::int(100)]
            )
            .unwrap()
            .as_int(),
            Some(100)
        );
    }
}
