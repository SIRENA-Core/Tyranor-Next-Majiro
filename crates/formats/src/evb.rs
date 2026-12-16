//! 只读 PE / EVB 文件视图。仅接受已验证的单根、无压缩、连续存储布局。
//! 虚拟路径只作索引键，不拼到本机路径上。
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Error, ErrorKind, Read, Seek, SeekFrom},
};

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "EVB 结构损坏或布局不受支持")
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
fn wide(b: &[u8]) -> u64 {
    u64::from_le_bytes(b[..8].try_into().unwrap())
}

#[derive(Clone, Copy, Debug)]
struct Span {
    start: u64,
    len: u64,
}
impl Span {
    fn part(self, offset: u64, len: u64) -> io::Result<Self> {
        check(offset <= self.len && len <= self.len - offset)?;
        Ok(Self {
            start: self.start + offset,
            len,
        })
    }
    fn read(self, src: &mut (impl Read + Seek), limit: usize) -> io::Result<Vec<u8>> {
        check(self.len <= limit as u64)?;
        src.seek(SeekFrom::Start(self.start))?;
        let mut buf = vec![0; self.len as usize];
        src.read_exact(&mut buf)?;
        Ok(buf)
    }
}

pub struct Container<R> {
    reader: R,
    files: BTreeMap<String, Span>,
    imports: Vec<String>,
}
impl<R: Read + Seek> Container<R> {
    /// 普通 PE 返回 None。识别出 EVB 后若元数据不完整则返回错误。
    pub fn open(mut reader: R) -> io::Result<Option<Self>> {
        let file = Span {
            start: 0,
            len: reader.seek(SeekFrom::End(0))?,
        };
        if file.len < 64 {
            return Ok(None);
        }
        let dos = file.part(0, 64)?.read(&mut reader, 64)?;
        if !dos.starts_with(b"MZ") {
            return Ok(None);
        }
        let pe = word(&dos[60..]) as u64;
        let coff = file.part(pe, 24)?.read(&mut reader, 24)?;
        check(pe >= 64 && coff.starts_with(b"PE\0\0"))?;
        let count = u16::from_le_bytes([coff[6], coff[7]]) as u64;
        let opt = u16::from_le_bytes([coff[20], coff[21]]) as u64;
        check((1..=96).contains(&count) && opt >= 2)?;
        let table = file.part(pe + 24 + opt, count * 40)?;
        let mut evb = None;
        let mut detour = None;
        let mut ranges = Vec::new();
        for s in table.read(&mut reader, 3840)?.chunks_exact(40) {
            let size = word(&s[16..]) as u64;
            if size == 0 {
                continue;
            }
            let span = file.part(word(&s[20..]) as u64, size)?;
            check(span.start >= table.start + table.len)?;
            ranges.push((span.start, span.start + size));
            match &s[..8] {
                b".enigma1" => check(evb.replace(span).is_none())?,
                b".detour\0" => check(detour.replace((span, word(&s[12..]))).is_none())?,
                _ => {}
            }
        }
        let Some(section) = evb else { return Ok(None) };
        check(opt >= 96 && file.part(pe + 24, 2)?.read(&mut reader, 2)? == [11, 1])?;
        ranges.sort_unstable();
        check(ranges.windows(2).all(|p| p[0].1 <= p[1].0))?;
        let header = section.part(0, 160)?.read(&mut reader, 160)?;
        let pos = word(&header[156..]) as u64;
        check(pos >= 160)?;
        let h = section.part(pos, 64)?.read(&mut reader, 64)?;
        check(
            h.starts_with(b"EVB\0\x40\0\0\0")
                && word(&h[16..]) == 1
                && word(&h[20..]) == 3
                && wide(&h[24..]) == 64,
        )?;
        let region = section.part(pos, wide(&h[48..]))?;
        let body = region.part(64, wide(&h[32..]))?;
        check(body.len + 64 == region.len)?;
        let size = wide(&body.part(0, 8)?.read(&mut reader, 8)?);
        check((19..=4 * 1024 * 1024).contains(&size))?;
        // 表长包含 64 位长度的高四字节，数据从长度字段起点 + 4 + size 开始。
        let bytes = body.part(4, size)?.read(&mut reader, 4 * 1024 * 1024)?;
        let mut index = Index {
            rest: &bytes,
            data: body.part(size + 4, body.len - size - 4)?,
            used: 0,
            seen: BTreeSet::new(),
            files: BTreeMap::new(),
        };
        check(index.take(15)? == [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0])?;
        index.node("", 1)?;
        check(index.rest.is_empty() && index.used == index.data.len)?;
        let imports = match detour {
            Some((span, rva)) => detour_imports(&span.read(&mut reader, 1024 * 1024)?, rva)?,
            None => vec![],
        };
        Ok(Some(Self {
            reader,
            files: index.files,
            imports,
        }))
    }
    pub fn imports(&self) -> &[String] {
        &self.imports
    }
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }
    fn span(&self, path: &str) -> io::Result<Span> {
        self.files
            .get(&path.to_lowercase())
            .copied()
            .ok_or_else(|| ErrorKind::NotFound.into())
    }
    pub fn size(&self, path: &str) -> io::Result<u64> {
        Ok(self.span(path)?.len)
    }
    /// 限制单次读取，归档成员可按区间访问。
    pub fn read_at(&mut self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        self.span(path)?
            .part(offset, len as u64)?
            .read(&mut self.reader, 16 * 1024 * 1024)
    }
}

fn detour_imports(d: &[u8], rva: u32) -> io::Result<Vec<String>> {
    check(d.starts_with(b"\x40\0\0\0Dtr\0") && d.len() >= 48 && word(&d[40..]) == rva)?;
    check(word(&d[8..]) >= 64)?;
    let mut names = vec![];
    let descriptors = d.get(word(&d[8..]) as usize..).ok_or_else(invalid)?;
    for desc in descriptors.chunks_exact(20).take(257) {
        if desc == [0; 20] {
            return Ok(names);
        }
        let i = word(&desc[12..]).checked_sub(rva).ok_or_else(invalid)? as usize;
        let tail = d.get(i..).ok_or_else(invalid)?;
        let n = tail
            .iter()
            .take(256)
            .position(|&v| v == 0)
            .ok_or_else(invalid)?;
        check(n > 0 && tail[..n].is_ascii())?;
        names.push(String::from_utf8_lossy(&tail[..n]).to_ascii_lowercase());
    }
    Err(invalid())
}

struct Index<'a> {
    rest: &'a [u8],
    data: Span,
    used: u64,
    seen: BTreeSet<String>,
    files: BTreeMap<String, Span>,
}
impl<'a> Index<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (part, rest) = self.rest.split_at_checked(n).ok_or_else(invalid)?;
        self.rest = rest;
        Ok(part)
    }
    fn node(&mut self, parent: &str, depth: u32) -> io::Result<()> {
        let h = self.take(12)?;
        check(
            depth <= 16
                && self.seen.len() < 8192
                && word(h) as usize == self.seen.len() + 1
                && word(&h[4..]) == depth,
        )?;
        let count = word(&h[8..]);
        let mut units = Vec::new();
        loop {
            let u = u16::from_le_bytes(self.take(2)?.try_into().unwrap());
            if u == 0 {
                break;
            }
            check(units.len() < 255)?;
            units.push(u);
        }
        let name = String::from_utf16(&units)
            .map_err(|_| invalid())?
            .to_lowercase();
        check(
            !name.is_empty()
                && !name.ends_with(['.', ' '])
                && !name
                    .chars()
                    .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)),
        )?;
        let path = if depth == 1 {
            check(name == "%default folder%")?;
            String::new()
        } else {
            format!("{parent}{name}")
        };
        check(path.len() <= 1024 && self.seen.insert(path.clone()))?;
        match self.take(2)? {
            [3, 0] => {
                self.take(28)?;
                check(count <= 8192)?;
                let prefix = if depth == 1 { path } else { format!("{path}/") };
                for _ in 0..count {
                    self.node(&prefix, depth + 1)?
                }
            }
            [2, 0] if depth > 1 && count == 0 => {
                let m = self.take(56)?;
                let len = wide(&m[1..]);
                check(
                    m[0] == 0
                        && m[37..40] == [0; 3]
                        && wide(&m[40..]) == self.used
                        && wide(&m[48..]) == len,
                )?;
                self.files.insert(path, self.data.part(self.used, len)?);
                self.used += len;
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
}

/// 供 ArcIndex::from_remote 按需访问嵌套归档。锁仅覆盖一次定位和读取。
impl<R: Read + Seek + Send> crate::remote::RemoteReader for std::sync::Mutex<Container<R>> {
    fn read_at(&self, name: &str, offset: u64, size: u32) -> Result<Vec<u8>, String> {
        self.lock()
            .map_err(|_| "EVB 读取锁已损坏")?
            .read_at(name, offset, size as usize)
            .map_err(|e| e.to_string())
    }

    fn size_of(&self, name: &str) -> Result<u64, String> {
        self.lock()
            .map_err(|_| "EVB 读取锁已损坏")?
            .size(name)
            .map_err(|e| e.to_string())
    }
}
