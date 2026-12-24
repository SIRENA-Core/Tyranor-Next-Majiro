//! 字符替换型汉化的对照表。
//!
//! 这类汉化不改脚本格式：译文先被换成其他合法的 CP932 汉字写进脚本，再由主程序导入的 DLL
//! 挂接 `TextOutA` / `GetTextExtentPoint32A`，绘字时按双字节码查表换回 Unicode。对照表是两个
//! 相邻的只读数组（u32 码点、u16 双字节码），各自与一个常量异或；常量是填表循环里的立即数。
//! 这里只把文件当数据读取：由指令结构定位数组和常量，不执行、不加载 DLL。

use encoding_rs::SHIFT_JIS;
use std::collections::HashSet;

const MIN_ENTRIES: usize = 64;
const MAX_ENTRIES: usize = 0x4000;
const MAX_IMPORTS: usize = 256;
/// 两次取数指令之间允许的最大距离。
const PAIR_WINDOW: usize = 32;
const EXECUTABLE: u32 = 0x2000_0000;

#[derive(Clone, Copy)]
struct Section {
    rva: u32,
    raw: usize,
    len: usize,
    flags: u32,
}

/// PE32 的只读视图，所有访问都做边界检查。
struct Pe<'a> {
    data: &'a [u8],
    base: u32,
    import_rva: u32,
    sections: Vec<Section>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

impl<'a> Pe<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        if !data.starts_with(b"MZ") {
            return None;
        }
        let pe = u32_at(data, 0x3C)? as usize;
        let optional = pe.checked_add(24)?;
        if data.get(pe..pe.checked_add(4)?)? != b"PE\0\0" || u16_at(data, optional)? != 0x10B {
            return None;
        }
        let count = usize::from(u16_at(data, pe + 6)?);
        let table = optional + usize::from(u16_at(data, pe + 20)?);
        if !(1..=96).contains(&count) {
            return None;
        }
        let mut sections = Vec::with_capacity(count);
        for index in 0..count {
            let at = table + index * 40;
            sections.push(Section {
                rva: u32_at(data, at + 12)?,
                len: u32_at(data, at + 16)? as usize,
                raw: u32_at(data, at + 20)? as usize,
                flags: u32_at(data, at + 36)?,
            });
        }
        let import_rva = if u32_at(data, optional + 92)? >= 2 {
            u32_at(data, optional + 104)?
        } else {
            0
        };
        Some(Self {
            data,
            base: u32_at(data, optional + 28)?,
            import_rva,
            sections,
        })
    }

    /// 从 `rva` 到所在节末尾的内容；文件被截断时返回 `None`。
    fn tail(&self, rva: u32) -> Option<&'a [u8]> {
        self.sections.iter().find_map(|section| {
            let offset = rva.checked_sub(section.rva)? as usize;
            if offset >= section.len {
                return None;
            }
            let end = section.raw.checked_add(section.len)?;
            self.data.get(section.raw + offset..end)
        })
    }

    fn slice(&self, address: u32, len: usize) -> Option<&'a [u8]> {
        self.tail(address.checked_sub(self.base)?)?.get(..len)
    }
}

/// PE32 导入表里的模块名。不是 PE32 或导入表损坏时返回已读到的部分。
pub fn imported_modules(data: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let Some(pe) = Pe::parse(data) else {
        return names;
    };
    let Some(table) = (pe.import_rva != 0).then(|| pe.tail(pe.import_rva)).flatten() else {
        return names;
    };
    for entry in table.chunks_exact(20).take(MAX_IMPORTS) {
        let name = u32_at(entry, 12).unwrap_or(0);
        if name == 0 {
            break;
        }
        let Some(bytes) = pe.tail(name) else { break };
        let bytes = &bytes[..bytes.len().min(256)];
        let Some(end) = bytes.iter().position(|&b| b == 0) else {
            break;
        };
        if let Ok(name) = std::str::from_utf8(&bytes[..end]) {
            names.push(name.to_owned());
        }
    }
    names
}

/// `op r32, [index*scale + disp32]` 紧跟 `xor eax, imm32`：返回（数组地址，异或常量，长度）。
fn indexed_load_xor(code: &[u8], opcode: &[u8], scale_bits: u8) -> Option<(u32, u32, usize)> {
    let rest = code.strip_prefix(opcode)?;
    // ModRM 目标固定为 eax；SIB 的基址位 101 表示只有 disp32。
    if *rest.first()? != 0x04 || rest.get(1)? & 0xC7 != scale_bits << 6 | 0x05 {
        return None;
    }
    let table = u32_at(rest, 2)?;
    (*rest.get(6)? == 0x35).then_some(())?;
    Some((table, u32_at(rest, 7)?, opcode.len() + 11))
}

/// 读取对照表：脚本里的双字节字符 → 应显示的字符。结构不符或任何一项非法时返回 `None`。
pub fn parse(dll: &[u8]) -> Option<Vec<(char, char)>> {
    let pe = Pe::parse(dll)?;
    let has = |name: &[u8]| dll.windows(name.len()).any(|window| window == name);
    if !has(b"TextOutA\0") || !has(b"GetTextExtentPoint32A\0") {
        return None;
    }
    for section in pe.sections.iter().filter(|s| s.flags & EXECUTABLE != 0) {
        let Some(code) = pe.tail(section.rva) else {
            continue;
        };
        for at in 0..code.len() {
            let Some((codes, code_key, len)) = indexed_load_xor(&code[at..], &[0x0F, 0xB7], 1)
            else {
                continue;
            };
            let next = at + len;
            let values = (next..code.len().min(next + PAIR_WINDOW))
                .find_map(|at| indexed_load_xor(&code[at..], &[0x8B], 2));
            if let Some((values, value_key, _)) = values {
                if let Some(table) = read_table(&pe, codes, code_key as u16, values, value_key) {
                    return Some(table);
                }
            }
        }
    }
    None
}

fn read_table(
    pe: &Pe<'_>,
    codes: u32,
    code_key: u16,
    values: u32,
    value_key: u32,
) -> Option<Vec<(char, char)>> {
    // 码点数组在前、双字节码数组紧随其后，间距即项数。
    let span = codes.checked_sub(values)? as usize;
    let count = span / 4;
    if span % 4 != 0 || !(MIN_ENTRIES..=MAX_ENTRIES).contains(&count) {
        return None;
    }
    let values = pe.slice(values, span)?;
    let codes = pe.slice(codes, count * 2)?;
    let mut seen = HashSet::with_capacity(count);
    let mut table = Vec::with_capacity(count);
    for (value, code) in values.chunks_exact(4).zip(codes.chunks_exact(2)) {
        let code = (u16_at(code, 0)? ^ code_key).to_be_bytes();
        let source = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&code)?;
        let mut chars = source.chars();
        let (Some(source), None) = (chars.next(), chars.next()) else {
            return None;
        };
        if !seen.insert(source) {
            return None;
        }
        let value = u32_at(value, 0)? ^ value_key;
        // 原程序把 0 当作“表中没有”，按原字节绘制。
        if value == 0 {
            continue;
        }
        let target = char::from_u32(value).filter(|c| !c.is_control())?;
        table.push((source, target));
    }
    Some(table)
}

/// 合成最小 PE32，供本仓库各 crate 的测试使用；不含任何真实程序或对照表内容。
#[doc(hidden)]
pub mod fixture {
    const BASE: u32 = 0x1000_0000;
    const CODE_KEY: u16 = 0x1234;
    const VALUE_KEY: u32 = 0x0BAD_CAFE;

    fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
        out[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// 两个节：0x1000 代码、0x2000 数据，文件偏移为 0x400 与 0x800。
    fn image(code: &[u8], data: &[u8], import_rva: u32) -> Vec<u8> {
        assert!(code.len() <= 0x400);
        let mut out = vec![0u8; 0x800 + data.len()];
        put(&mut out, 0, b"MZ");
        put(&mut out, 0x3C, &0x80u32.to_le_bytes());
        put(&mut out, 0x80, b"PE\0\0");
        put(&mut out, 0x86, &2u16.to_le_bytes());
        put(&mut out, 0x94, &0xE0u16.to_le_bytes());
        put(&mut out, 0x98, &0x10Bu16.to_le_bytes());
        put(&mut out, 0x98 + 28, &BASE.to_le_bytes());
        put(&mut out, 0x98 + 92, &16u32.to_le_bytes());
        put(&mut out, 0x98 + 104, &import_rva.to_le_bytes());
        for (index, (rva, len, raw, flags)) in [
            (0x1000u32, 0x400u32, 0x400u32, 0x6000_0020u32),
            (0x2000, data.len() as u32, 0x800, 0x4000_0040),
        ]
        .into_iter()
        .enumerate()
        {
            let at = 0x178 + index * 40;
            for (field, value) in [(8, len), (12, rva), (16, len), (20, raw), (36, flags)] {
                put(&mut out, at + field, &value.to_le_bytes());
            }
        }
        put(&mut out, 0x400, code);
        put(&mut out, 0x800, data);
        out
    }

    /// 带一条导入记录的主程序。
    pub fn exe(module: &str) -> Vec<u8> {
        let mut data = vec![0u8; 40];
        put(&mut data, 12, &0x2028u32.to_le_bytes());
        data.extend_from_slice(module.as_bytes());
        data.push(0);
        image(&[], &data, 0x2000)
    }

    /// 含对照表与填表循环的 DLL；`pairs` 为（双字节码，码点）。
    pub fn dll(pairs: &[(u16, u32)]) -> Vec<u8> {
        let mut data = Vec::new();
        for (_, value) in pairs {
            data.extend_from_slice(&(value ^ VALUE_KEY).to_le_bytes());
        }
        for (code, _) in pairs {
            data.extend_from_slice(&(code ^ CODE_KEY).to_le_bytes());
        }
        data.extend_from_slice(b"TextOutA\0GetTextExtentPoint32A\0");
        let values = BASE + 0x2000;
        let codes = values + pairs.len() as u32 * 4;
        let mut code = vec![0x90, 0x0F, 0xB7, 0x04, 0x75];
        code.extend_from_slice(&codes.to_le_bytes());
        code.push(0x35);
        code.extend_from_slice(&u32::from(CODE_KEY).to_le_bytes());
        code.extend_from_slice(&[0x66, 0x89, 0x44, 0x24, 0x08, 0x8B, 0x04, 0xB5]);
        code.extend_from_slice(&values.to_le_bytes());
        code.push(0x35);
        code.extend_from_slice(&VALUE_KEY.to_le_bytes());
        image(&code, &data, 0)
    }

    /// 从 0x889F（CP932 一级汉字区开头）起的合成对照：第 n 个汉字 → U+4E00 + n。
    pub fn pairs() -> Vec<(u16, u32)> {
        (0..90).map(|n| (0x889F + n, 0x4E00 + u32::from(n))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_table_and_imports_from_structure() {
        let mut pairs = fixture::pairs();
        pairs[1].1 = 0x2_0000;
        pairs[2].1 = 0;
        let table = parse(&fixture::dll(&pairs)).expect("table");
        assert_eq!(table.len(), pairs.len() - 1);
        assert_eq!(table[0], ('亜', '\u{4E00}'));
        assert_eq!(table[1].1, '\u{20000}');
        assert!(!table.iter().any(|(source, _)| *source == '娃'));
        assert_eq!(imported_modules(&fixture::exe("Patch.dll")), ["Patch.dll"]);
        assert!(imported_modules(b"MZ").is_empty());
    }

    #[test]
    fn rejects_mismatched_or_damaged_data() {
        let pairs = fixture::pairs();
        let good = fixture::dll(&pairs);
        // 任意位置截断都不能崩溃，也不能返回残缺的表。
        for len in 0..good.len() {
            assert!(parse(&good[..len]).is_none(), "len={len}");
            imported_modules(&good[..len]);
        }
        // 没有挂接绘字函数。
        let mut other = good.clone();
        let at = other.windows(8).position(|w| w == b"TextOutA").unwrap();
        other[at] = b'X';
        assert!(parse(&other).is_none());
        // 指令结构不符。
        let mut other = good.clone();
        other[0x400 + 9] = 0x05;
        assert!(parse(&other).is_none());
        // 数组地址越界。
        let mut other = good.clone();
        other[0x400 + 8] = 0x7F;
        assert!(parse(&other).is_none());
        // 重复的双字节码、非法双字节码、非法码点、项数过少。
        let mut bad = pairs.clone();
        bad[5].0 = bad[4].0;
        assert!(parse(&fixture::dll(&bad)).is_none());
        let mut bad = pairs.clone();
        bad[5].0 = 0x8130;
        assert!(parse(&fixture::dll(&bad)).is_none());
        let mut bad = pairs.clone();
        bad[5].1 = 0xD800;
        assert!(parse(&fixture::dll(&bad)).is_none());
        assert!(parse(&fixture::dll(&pairs[..10])).is_none());
    }
}
