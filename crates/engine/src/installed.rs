//! 现成汉化包的静态探测和逻辑文本恢复。不执行 PE，也不改写 MJO。
use formats::{evb::Container, script::MjoFile};
use std::{
    io::{Read, Seek},
    ops::Range,
    sync::{Arc, Mutex},
};

const MAX_MEMBER: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;
#[derive(Debug, PartialEq)]
pub enum Replacement {
    /// 字符串常量也可能用作标识符。未改变的原始值不应重新编码。
    Push(String),
    /// 同一逻辑行允许重新分行，段数未必等于源指令数。
    Text(Vec<String>),
}
#[derive(Debug, PartialEq)]
pub struct Row {
    /// 解密后字节码中的半开区间，包含组内换行控制，不含末尾的处理指令。
    pub code: Range<usize>,
    pub source_count: usize,
    pub unchanged: bool,
    pub replacement: Replacement,
}

fn decode(bytes: &[u8], encoding: &'static encoding_rs::Encoding) -> Result<String, String> {
    encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|s| s.into_owned())
        .ok_or_else(|| format!("无效的 {} 文本", encoding.name()))
}

enum Lines<'a> {
    Wide(std::str::SplitTerminator<'a, &'static str>),
    Bytes(std::slice::Split<'a, u8, fn(&u8) -> bool>),
}
impl Lines<'_> {
    fn next(&mut self, source: &[u8]) -> Result<Option<(String, bool)>, String> {
        match self {
            Self::Wide(lines) => Ok(lines.next().map(|s| {
                let same = encoding_rs::SHIFT_JIS
                    .decode_without_bom_handling_and_without_replacement(source)
                    .is_some_and(|original| original == s);
                (s.to_owned(), same)
            })),
            Self::Bytes(lines) => {
                let Some(line) = lines.next() else {
                    return Ok(None);
                };
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                // 无 BOM 时原 DLL 原样复制。原字节相同的标识符保留 CP932，
                // 仅在已确认 GB2312_CHARSET 机制下将变更行按 GBK 解释。
                let same = line == source;
                Ok(Some((
                    decode(
                        line,
                        if same {
                            encoding_rs::SHIFT_JIS
                        } else {
                            encoding_rs::GBK
                        },
                    )?,
                    same,
                )))
            }
        }
    }
}

fn operand(code: &[u8], ip: usize) -> Result<(&[u8], usize), String> {
    let len = vm::instruction_size(code, ip).ok_or_else(|| format!("无效指令 {ip:#x}"))?;
    let end = ip + len;
    let s = code[ip + 4..end]
        .strip_suffix(&[0])
        .ok_or("缺少字符串终止符")?;
    if s.contains(&0) {
        return Err("内嵌 NUL".into());
    }
    Ok((s, end))
}

fn restore(code: &[u8], txt: &[u8]) -> Result<Vec<Row>, String> {
    if code.len() > MAX_MEMBER || txt.len() > MAX_MEMBER || txt.is_empty() {
        return Err("脚本或文本大小异常".into());
    }
    let wide;
    let mut lines = if let Some(body) = txt.strip_prefix(b"\xff\xfe") {
        wide = decode(body, encoding_rs::UTF_16LE)?;
        Lines::Wide(wide.split_terminator("\r\n"))
    } else {
        if txt
            .split_inclusive(|&b| b == b'\n')
            .any(|s| s.ends_with(b"\n") && !s.ends_with(b"\r\n"))
            || txt.ends_with(b"\r")
        {
            return Err("TXT 需要 CRLF 行分隔符".into());
        }
        Lines::Bytes(
            txt.strip_suffix(b"\r\n")
                .unwrap_or(txt)
                .split(|&b| b == b'\n'),
        )
    };
    let mut rows = Vec::new();
    let mut ip = 0;
    let mut segments = 0;
    while ip < code.len() {
        let start = ip;
        let len = vm::instruction_size(code, ip).ok_or_else(|| format!("无效指令 {ip:#x}"))?;
        let op = u16::from_le_bytes([code[ip], code[ip + 1]]);
        if !vm::is_valid_outer_opcode(op) {
            return Err(format!("未知指令 {op:#x} @ {ip:#x}"));
        }
        if !matches!(op, 0x801 | 0x840) {
            ip += len;
            continue;
        }
        let (s, end) = operand(code, ip)?;
        ip = end;
        let push = op == 0x801;
        if push && !matches!(s.first(), Some(0x81..=0xff)) {
            continue;
        }
        let mut original = s.to_vec();
        let mut count = 1;
        // textproc / ctrl("n") / line(u16) / text。只合并完整序列。
        while !push
            && code[ip..].starts_with(&[0x41, 8, 0x42, 8, 2, 0, b'n', 0, 0x3a, 8])
            && code.get(ip + 12..ip + 14) == Some(&[0x40, 8])
        {
            let (s, end) = operand(code, ip + 12)?;
            original.extend_from_slice(br"\n");
            original.extend_from_slice(s);
            ip = end;
            count += 1;
        }
        let (line, unchanged) = lines.next(&original)?.ok_or("TXT 缺行")?;
        if line.contains(['\0', '\r', '\n', '\u{fffd}']) {
            return Err("TXT 含非法字符或分隔符".into());
        }
        segments += 1 + line.matches(r"\n").count();
        if rows.len() >= MAX_ROWS || segments > MAX_ROWS * 2 {
            return Err("文本条目过多".into());
        }
        let replacement = if push {
            if line.contains(r"\n") {
                return Err("PushStr 不允许换行".into());
            }
            Replacement::Push(line)
        } else {
            Replacement::Text(line.split(r"\n").map(str::to_owned).collect())
        };
        rows.push(Row {
            code: start..ip,
            source_count: count,
            unchanged,
            replacement,
        });
    }
    if lines.next(&[])?.is_some() || rows.is_empty() {
        return Err("TXT 行数不匹配或无可替换文本".into());
    }
    Ok(rows)
}

pub struct Installed<R> {
    container: Arc<Mutex<Container<R>>>,
    scripts: Vec<String>,
}
impl<R: Read + Seek> Installed<R> {
    pub fn scripts(&self) -> &[String] {
        &self.scripts
    }
    /// 与嵌套归档索引共享同一个只读句柄，避免按路径重新打开候选。
    pub fn container(&self) -> Arc<Mutex<Container<R>>> {
        Arc::clone(&self.container)
    }
    /// 保留配套源脚本的指令地址，供 VM 按偏移替换。
    pub fn script(&self, name: &str) -> Result<(MjoFile, Vec<Row>), String> {
        let key = name.to_lowercase();
        if self.scripts.binary_search(&key).is_err() {
            return Err("未配对的脚本".into());
        }
        let mut c = self.container.lock().map_err(|_| "EVB 读取锁已损坏")?;
        read_pair(&mut c, &key)
    }
}

fn member<R: Read + Seek>(
    c: &mut Container<R>,
    path: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let size = c.size(path).map_err(|e| format!("{path}: {e}"))?;
    if size > limit as u64 {
        return Err("汉化成员过大".into());
    }
    c.read_at(path, 0, size as usize).map_err(|e| e.to_string())
}
fn read_pair<R: Read + Seek>(
    c: &mut Container<R>,
    name: &str,
) -> Result<(MjoFile, Vec<Row>), String> {
    let (m, t) = pair(name);
    let script = MjoFile::parse(&member(c, &m, MAX_MEMBER)?).map_err(|e| e.to_string())?;
    let rows = restore(&script.data, &member(c, &t, MAX_MEMBER)?)?;
    Ok((script, rows))
}
fn pair(name: &str) -> (String, String) {
    (
        format!("#mjo/{name}"),
        format!("#txt/{}.txt", name.strip_suffix(".mjo").unwrap_or(name)),
    )
}

fn hook(d: &[u8]) -> bool {
    if !d.starts_with(b"MZ") || d.len() < 64 {
        return false;
    }
    let pe = u32::from_le_bytes(d[60..64].try_into().unwrap()) as usize;
    let Some(header) = d.get(pe..).and_then(|s| s.get(..24)) else {
        return false;
    };
    if !header.starts_with(b"PE\0\0\x4c\x01") || header[23] & 0x20 == 0 {
        return false;
    }
    // LOGFONTA.lfCharSet = GB2312_CHARSET，结合 Detours 实际导入和打包器特征。
    d.windows(4).any(|s| s == [0xc6, 0x40, 0x17, 0x86])
        && ["SetMJOHook", r"\#txt\", r"\#mjo\", "lines cnt error"]
            .iter()
            .all(|s| {
                let key: Vec<_> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
                d.windows(key.len()).any(|w| w == key)
            })
}

pub fn detect<R: Read + Seek>(reader: R) -> Result<Installed<R>, String> {
    let mut c = Container::open(reader)
        .map_err(|e| e.to_string())?
        .ok_or("没有 EVB 数据")?;
    let mut found = false;
    let mut budget = 64 * 1024 * 1024u64;
    for dll in c.imports().to_owned() {
        if dll.ends_with(".dll") && !dll.contains(['/', '\\']) && c.size(&dll).is_ok() {
            let bytes = member(&mut c, &dll, 2 * 1024 * 1024)?;
            budget = budget.checked_sub(bytes.len() as u64).ok_or("探测超限")?;
            if hook(&bytes) {
                found = true;
                break;
            }
        }
    }
    if !found {
        return Err("缺少受支持的中文 MJO 钩子特征".into());
    }
    let scripts: Vec<_> = c
        .paths()
        .filter_map(|p| p.strip_prefix("#mjo/"))
        .filter(|s| s.ends_with(".mjo") && !s.contains('/'))
        .map(str::to_owned)
        .collect();
    if scripts.is_empty() || scripts.len() > 2048 {
        return Err("配套脚本数量异常".into());
    }
    // 启动前逐对验证，及时丢弃，避免进入剧情后才发现某一对行数不符。
    for name in &scripts {
        let (m, t) = pair(name);
        for path in [m, t] {
            budget = budget
                .checked_sub(c.size(&path).map_err(|e| format!("{path}: {e}"))?)
                .ok_or("探测超限")?;
        }
        read_pair(&mut c, name).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(Installed {
        container: Arc::new(Mutex::new(c)),
        scripts,
    })
}

/// 调用方提供同目录常规文件及延迟打开函数。只有验证成功的候选能入选。
pub fn select<R: Read + Seek>(
    mut names: Vec<String>,
    mut open: impl FnMut(&str) -> std::io::Result<R>,
    mut warn: impl FnMut(&str, &str),
) -> Option<(String, Installed<R>)> {
    names.sort();
    for name in names {
        if name.is_empty()
            || name.contains(['/', '\\', ':', '\0'])
            || matches!(name.as_str(), "." | "..")
        {
            warn(&name, "候选必须是同目录文件名");
            continue;
        }
        match open(&name).map_err(|e| e.to_string()).and_then(detect) {
            Ok(package) => return Some((name, package)),
            Err(reason) => warn(&name, &reason),
        }
    }
    None
}

#[cfg(test)]
mod tests;
