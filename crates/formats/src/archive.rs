use encoding_rs::SHIFT_JIS;
use std::path::PathBuf;
const MAX_ARC_ENTRIES: usize = 1_000_000;
#[derive(Debug)]
pub struct Archive {
    pub version: ArcVersion,
    pub entries: Vec<ArcEntry>,
}
#[derive(Debug)]
pub struct ArcEntry {
    pub name: String,
    pub data: Vec<u8>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcVersion {
    V1,
    V2,
    V3,
}
impl Archive {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        Self::parse_with(data, false)
    }
    pub fn parse_with(data: &[u8], decode_sjis: bool) -> Result<Self, String> {
        let _ = decode_sjis;
        let directory = parse_directory(data, data.len() as u64)?;
        let mut entries = Vec::with_capacity(directory.names.len());
        for (name, (offset, size)) in directory.names.into_iter().zip(directory.entries) {
            let start = offset as usize;
            let end = start
                .checked_add(size as usize)
                .ok_or_else(|| "entry data range overflow".to_string())?;
            let entry_data = data
                .get(start..end)
                .ok_or_else(|| "entry data range outside archive".to_string())?
                .to_vec();
            entries.push(ArcEntry {
                name,
                data: entry_data,
            });
        }
        Ok(Archive {
            version: directory.version,
            entries,
        })
    }
}
struct ArcDirectory {
    version: ArcVersion,
    names: Vec<String>,
    entries: Vec<(u32, u32)>,
}
// 参考 majiro_core.cpp:77-124：表长/名字 NUL 数/V1 终止项/成员范围与重叠校验
fn parse_directory(data: &[u8], total: u64) -> Result<ArcDirectory, String> {
    if data.len() < 28 {
        return Err("too small".into());
    }
    let magic_end = data[..16].iter().position(|&b| b == 0).unwrap_or(16);
    let magic = std::str::from_utf8(&data[..magic_end]).map_err(|_| "bad magic")?;
    let version = match magic {
        "MajiroArcV1.000" => ArcVersion::V1,
        "MajiroArcV2.000" => ArcVersion::V2,
        "MajiroArcV3.000" => ArcVersion::V3,
        _ => return Err(format!("unknown magic: '{}'", magic)),
    };
    let count = slip(data, 4) as usize;
    let names_off = slip(data, 5) as usize;
    let data_off = slip(data, 6) as usize;
    if count > MAX_ARC_ENTRIES {
        return Err(format!("count too large: {}", count));
    }
    let entry_size = match version {
        ArcVersion::V1 => 8,
        ArcVersion::V2 => 12,
        ArcVersion::V3 => 16,
    };
    let table_entries = if version == ArcVersion::V1 { count + 1 } else { count };
    let table_size = table_entries
        .checked_mul(entry_size)
        .ok_or_else(|| "entry table size overflow".to_string())?;
    let table_end = 0x1Cusize
        .checked_add(table_size)
        .ok_or_else(|| "entry table end overflow".to_string())?;
    if table_end != names_off {
        return Err(
            format!(
                "table size mismatch: table_end=0x{:X} names_off=0x{:X}", table_end,
                names_off
            ),
        );
    }
    if names_off > data_off || data_off > data.len() || data_off as u64 > total {
        return Err("bad offsets".into());
    }
    let table = &data[0x1C..table_end];
    let names_data = &data[names_off..data_off];
    if version == ArcVersion::V1 {
        let terminal = count * entry_size;
        let hash = slip(table, terminal / 4);
        let end = slip(table, terminal / 4 + 1);
        if hash != 0 || u64::from(end) != total {
            return Err("invalid ARC V1 terminal entry".into());
        }
    }
    let nul_count = names_data.iter().filter(|&&b| b == 0).count();
    if nul_count != count {
        return Err(
            format!("ARC filename count mismatch: expected {count} NULs, found {nul_count}"),
        );
    }
    if !names_data.is_empty() && names_data[names_data.len() - 1] != 0 {
        return Err("unterminated ARC filename table".into());
    }
    if count == 0 && !names_data.is_empty() {
        return Err("nonempty ARC names for empty archive".into());
    }
    let mut names = Vec::with_capacity(count);
    let mut name_at = 0usize;
    for _ in 0..count {
        let end = names_data[name_at..]
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| "unterminated ARC filename".to_string())? + name_at;
        if end == name_at {
            return Err("empty ARC filename".into());
        }
        names.push(decode_name(&names_data[name_at..end]));
        name_at = end + 1;
    }
    if name_at != names_data.len() {
        return Err("ARC filename table has trailing bytes".into());
    }
    let hash_size = match version {
        ArcVersion::V3 => 8,
        _ => 4,
    };
    let mut entries = Vec::with_capacity(count);
    let mut spans: Vec<(u64, u64)> = Vec::new();
    for i in 0..count {
        let entry_off = i * entry_size;
        let data_offset = slip(table, (entry_off + hash_size) / 4);
        let data_size = match version {
            ArcVersion::V1 => {
                let next = slip(table, (entry_off + entry_size + hash_size) / 4);
                if next < data_offset {
                    return Err(format!("descending ARC V1 offsets at entry {i}"));
                }
                next - data_offset
            }
            _ => slip(table, (entry_off + hash_size + 4) / 4),
        };
        let start = u64::from(data_offset);
        let end = start + u64::from(data_size);
        if start < data_off as u64 || end > total {
            return Err(
                format!("entry {i} data range 0x{start:X}..0x{end:X} outside archive"),
            );
        }
        if data_size > 0 {
            spans.push((start, end));
        }
        entries.push((data_offset, data_size));
    }
    spans.sort_unstable();
    if spans.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err("overlapping ARC members".into());
    }
    Ok(ArcDirectory {
        version,
        names,
        entries,
    })
}
fn slip(bytes: &[u8], idx: usize) -> u32 {
    let s = idx * 4;
    if s + 4 > bytes.len() {
        0
    } else {
        u32::from_le_bytes([bytes[s], bytes[s + 1], bytes[s + 2], bytes[s + 3]])
    }
}
fn decode_name(name_bytes: &[u8]) -> String {
    let (cow, _, had_errors) = SHIFT_JIS.decode(name_bytes);
    if had_errors {
        String::from_utf8_lossy(name_bytes).into_owned()
    } else {
        cow.into_owned()
    }
}
#[derive(Debug, Clone)]
struct IndexEntry {
    data_offset: u32,
    data_size: u32,
}
pub struct ArcIndex {
    path: PathBuf,
    memory: Option<Vec<u8>>,
    remote: Option<(std::sync::Arc<dyn crate::remote::RemoteReader>, String)>,
    version: ArcVersion,
    files: std::collections::HashMap<String, IndexEntry>,
}
impl ArcIndex {
    pub fn archive_stem(&self) -> &str {
        self.path.file_stem().and_then(|s| s.to_str()).unwrap_or_default()
    }
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(&path)
            .map_err(|e| format!("open {}: {}", path.display(), e))?;
        let archive_len = file
            .metadata()
            .map_err(|e| format!("stat {}: {}", path.display(), e))?
            .len();
        let mut header = [0u8; 28];
        file.read_exact(&mut header)
            .map_err(|e| format!("read header {}: {}", path.display(), e))?;
        let data_off = slip(&header, 6) as usize;
        if data_off < header.len() || data_off as u64 > archive_len {
            return Err("bad data_off".into());
        }
        let mut metadata = vec![0u8; data_off];
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.read_exact(&mut metadata))
            .map_err(|e| format!("read index {}: {}", path.display(), e))?;
        Self::parse(&metadata, path, archive_len, None)
    }
    pub fn from_memory(data: Vec<u8>) -> Result<Self, String> {
        let archive_len = data.len() as u64;
        let memory = Some(data);
        let index = Self::parse(
            memory.as_deref().unwrap(),
            PathBuf::new(),
            archive_len,
            None,
        )?;
        Ok(Self { memory, ..index })
    }
    pub fn from_remote(
        reader: std::sync::Arc<dyn crate::remote::RemoteReader>,
        name: &str,
    ) -> Result<Self, String> {
        let archive_len = reader.size_of(name)?;
        let header = reader.read_at(name, 0, 28)?;
        let data_off = slip(&header, 6) as u64;
        if data_off < 28 || data_off > archive_len {
            return Err("bad data_off".into());
        }
        if data_off > u32::MAX as u64 {
            return Err("archive index prefix exceeds u32 range".into());
        }
        let metadata = reader.read_at(name, 0, data_off as u32)?;
        let mut index = Self::parse(&metadata, PathBuf::from(name), archive_len, None)?;
        index.remote = Some((reader, name.to_string()));
        Ok(index)
    }
    fn parse(
        data: &[u8],
        path: PathBuf,
        archive_len: u64,
        memory: Option<Vec<u8>>,
    ) -> Result<Self, String> {
        let directory = parse_directory(data, archive_len)?;
        let mut files = std::collections::HashMap::with_capacity(directory.entries.len());
        for (name, (data_offset, data_size)) in directory.names.into_iter().zip(directory.entries) {
            let name = name.to_lowercase();
            files.insert(
                name,
                IndexEntry {
                    data_offset,
                    data_size,
                },
            );
        }
        Ok(Self {
            path,
            memory,
            remote: None,
            version: directory.version,
            files,
        })
    }
    pub fn find_name(&self, name: &str) -> Option<(u32, u32)> {
        let key = name.to_lowercase();
        self.files.get(&key).map(|e| (e.data_offset, e.data_size))
    }
    pub fn read(&self, offset: u32, size: u32) -> Result<Vec<u8>, std::io::Error> {
        if let Some(bytes) = &self.memory {
            let start = offset as usize;
            let end = start + size as usize;
            return bytes
                .get(start..end)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "entry range outside memory archive",
                    )
                });
        }
        if let Some((reader, name)) = &self.remote {
            return reader
                .read_at(name, u64::from(offset), size)
                .map_err(std::io::Error::other);
        }
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(&self.path)?;
        file.seek(SeekFrom::Start(offset as u64))?;
        let mut buf = vec![0u8; size as usize];
        file.read_exact(&mut buf)?;
        Ok(buf)
    }
    pub fn find(&self, name: &str) -> Option<Vec<u8>> {
        let (off, size) = self.find_name(name)?;
        self.read(off, size).ok()
    }
    pub fn entry_count(&self) -> usize {
        self.files.len()
    }
    /// 成员名（已转小写，与 `find_name` 的查找键一致），顺序不保证。
    pub fn entry_names(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }
    pub fn version(&self) -> ArcVersion {
        self.version
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn arc_fixture(version: u8, members: &[(&[u8], &[u8])]) -> Vec<u8> {
        let entry_size = match version {
            1 => 8,
            2 => 12,
            _ => 16,
        };
        let mut names = Vec::new();
        for (name, _) in members {
            names.extend_from_slice(name);
            names.push(0);
        }
        let names_off = 0x1C + (members.len() + usize::from(version == 1)) * entry_size;
        let data_off = names_off + names.len();
        let mut table = Vec::new();
        let mut cursor = data_off;
        for (name, payload) in members {
            let hash = crate::crypto::crc32(name);
            match version {
                1 => {
                    table.extend_from_slice(&hash.to_le_bytes());
                    table.extend_from_slice(&(cursor as u32).to_le_bytes());
                }
                2 => {
                    table.extend_from_slice(&hash.to_le_bytes());
                    table.extend_from_slice(&(cursor as u32).to_le_bytes());
                    table.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                }
                _ => {
                    table.extend_from_slice(&(u64::from(hash)).to_le_bytes());
                    table.extend_from_slice(&(cursor as u32).to_le_bytes());
                    table.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                }
            }
            cursor += payload.len();
        }
        if version == 1 {
            table.extend_from_slice(&0u32.to_le_bytes());
            table.extend_from_slice(&(cursor as u32).to_le_bytes());
        }
        let mut out = Vec::new();
        out.extend_from_slice(format!("MajiroArcV{version}.000").as_bytes());
        out.push(0);
        assert_eq!(out.len(), 16);
        out.extend_from_slice(&(members.len() as u32).to_le_bytes());
        out.extend_from_slice(&(names_off as u32).to_le_bytes());
        out.extend_from_slice(&(data_off as u32).to_le_bytes());
        out.extend_from_slice(&table);
        out.extend_from_slice(&names);
        for (_, payload) in members {
            out.extend_from_slice(payload);
        }
        out
    }
    fn assert_rejected(bytes: &[u8]) {
        assert!(Archive::parse(bytes).is_err(), "Archive::parse accepted bad fixture");
        assert!(
            ArcIndex::from_memory(bytes.to_vec()).is_err(),
            "ArcIndex accepted bad fixture"
        );
    }
    #[test]
    fn parses_minimal_v1_v2_v3_archives() {
        let members: Vec<(&[u8], &[u8])> = vec![
            (&b"start.mjo"[..], &b"script\0payload"[..]),
            (&b"\x95\x5c.rct"[..], &b""[..]),
            (&b"last.bin"[..], &[0u8, 1, 2, 3, 4][..]),
        ];
        for version in [1u8, 2, 3] {
            let bytes = arc_fixture(version, &members);
            let archive = Archive::parse(&bytes).expect("archive parses");
            let expected_version = match version {
                1 => ArcVersion::V1,
                2 => ArcVersion::V2,
                _ => ArcVersion::V3,
            };
            assert_eq!(archive.version, expected_version);
            assert_eq!(archive.entries.len(), members.len());
            assert_eq!(archive.entries[0].name, "start.mjo");
            assert_eq!(archive.entries[1].name, "表.rct");
            assert_eq!(archive.entries[2].name, "last.bin");
            for (entry, (_, payload)) in archive.entries.iter().zip(&members) {
                assert_eq!(entry.data, *payload);
            }
            let index = ArcIndex::from_memory(bytes).expect("index parses");
            assert_eq!(index.version(), expected_version);
            assert_eq!(index.entry_count(), members.len());
            let (off, size) = index.find_name("START.MJO").expect("case-insensitive lookup");
            assert_eq!(index.read(off, size).unwrap(), members[0].1);
            assert_eq!(index.find("last.bin").unwrap(), members[2].1);

            let empty = arc_fixture(version, &[]);
            assert!(Archive::parse(&empty).unwrap().entries.is_empty());
            assert_eq!(ArcIndex::from_memory(empty).unwrap().entry_count(), 0);
        }
    }
    #[test]
    fn rejects_missing_v1_terminal_entry() {
        // V1 只有 count 个条目、缺少终止项：表长与 names_off 不匹配
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"MajiroArcV1.000\0");
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&36u32.to_le_bytes());
        bytes.extend_from_slice(&38u32.to_le_bytes());
        bytes.extend_from_slice(&crate::crypto::crc32(b"a").to_le_bytes());
        bytes.extend_from_slice(&38u32.to_le_bytes());
        bytes.extend_from_slice(b"a\0");
        bytes.extend_from_slice(b"xy");
        assert_rejected(&bytes);
        let mut bad_terminal = arc_fixture(1, &[(&b"a"[..], &b"123"[..])]);
        let terminal = 0x1C + 8;
        let short_total = bad_terminal.len() as u32 - 1;
        bad_terminal[terminal + 4..terminal + 8].copy_from_slice(&short_total.to_le_bytes());
        assert_rejected(&bad_terminal);
        let mut bad_hash = arc_fixture(1, &[(&b"a"[..], &b"123"[..])]);
        bad_hash[terminal..terminal + 4].copy_from_slice(&1u32.to_le_bytes());
        assert_rejected(&bad_hash);
    }
    #[test]
    fn rejects_v1_descending_offsets() {
        let mut bytes = arc_fixture(1, &[(&b"a"[..], &b"123"[..]), (&b"b"[..], &b"456"[..])]);
        // entry0 offset 字段在 0x1C+4；把它改到大于 entry1 的起始偏移
        let entry0_off = 0x1C + 4;
        let data_off = u32::from_le_bytes(bytes[entry0_off..entry0_off + 4].try_into().unwrap());
        bytes[entry0_off..entry0_off + 4].copy_from_slice(&(data_off + 4).to_le_bytes());
        assert_rejected(&bytes);
    }
    #[test]
    fn rejects_name_table_mismatches() {
        let base = arc_fixture(2, &[(&b"a"[..], &b"1"[..]), (&b"b"[..], &b"2"[..])]);
        let names_off = u32::from_le_bytes(base[20..24].try_into().unwrap()) as usize;
        // NUL 数不足（去掉终止符）
        let mut bytes = base.clone();
        bytes[names_off + 3] = b'c';
        assert_rejected(&bytes);
        // NUL 数过多（名字中混入 0）
        let mut bytes = base.clone();
        bytes[names_off + 2] = 0;
        assert_rejected(&bytes);
        // 空文件名（NUL 数仍等于 count）
        let empty_name = arc_fixture(2, &[(&b""[..], &b"1"[..]), (&b"b"[..], &b"2"[..])]);
        assert_rejected(&empty_name);
        // 末尾没有 NUL
        let mut bytes = arc_fixture(2, &[(&b"abc"[..], &b"1"[..])]);
        let names_off = u32::from_le_bytes(bytes[20..24].try_into().unwrap()) as usize;
        bytes[names_off + 3] = b'x';
        assert_rejected(&bytes);
    }
    #[test]
    fn rejects_overlapping_and_out_of_range_members() {
        let mut bytes = arc_fixture(2, &[(&b"a"[..], &b"123"[..]), (&b"b"[..], &b"456"[..])]);
        let data_off = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        // 第二个成员回指第一个成员的起始位置造成重叠
        bytes[0x1C + 12 + 4..0x1C + 12 + 8].copy_from_slice(&data_off.to_le_bytes());
        assert_rejected(&bytes);
        let mut bytes = arc_fixture(2, &[(&b"a"[..], &b"123"[..]), (&b"b"[..], &b"456"[..])]);
        bytes[0x1C + 12 + 8..0x1C + 12 + 12].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        assert_rejected(&bytes);
        let mut bytes = arc_fixture(2, &[(&b"a"[..], &b"123"[..])]);
        bytes[0x1C + 4..0x1C + 8].copy_from_slice(&0u32.to_le_bytes());
        assert_rejected(&bytes);
        let mut bytes = arc_fixture(2, &[(&b"a"[..], &b"123"[..])]);
        bytes[16..20].copy_from_slice(&1_000_001u32.to_le_bytes());
        assert_rejected(&bytes);
    }
}
