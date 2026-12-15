use crate::crypto::x1_crypt;
pub const NO_MAIN_OFFSET: u32 = 0xFFFF_FFFF;
#[derive(Debug)]
pub struct MjoFile {
    pub magic: String,
    pub encrypted: bool,
    pub main_offset: u32,
    pub line_count: u32,
    pub entry_count: u32,
    pub entries: Vec<MjoEntry>,
    pub data: Vec<u8>,
    pub data_size: u32,
}
#[derive(Debug, Clone)]
pub struct MjoEntry {
    pub name_hash: u32,
    pub offset: u32,
}
#[derive(Debug)]
pub enum MjoError {
    TooSmall,
    BadMagic(String),
    TooManyEntries(u32),
    InvalidOffset {
        kind: &'static str,
        index: Option<usize>,
        offset: u32,
        data_size: u32,
    },
    BytecodeSizeMismatch {
        declared: usize,
        actual: usize,
    },
    Truncated,
    Io(std::io::Error),
}
impl std::fmt::Display for MjoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MjoError::TooSmall => write!(f, "file too small for .mjo header"),
            MjoError::BadMagic(s) => write!(f, "unknown magic: '{}'", s),
            MjoError::TooManyEntries(n) => write!(f, "entry count too large: {}", n),
            MjoError::InvalidOffset { kind, index, offset, data_size } => {
                match index {
                    Some(index) => {
                        write!(
                            f,
                            "{kind} {index} offset 0x{offset:X} exceeds code size 0x{data_size:X}"
                        )
                    }
                    None => {
                        write!(
                            f,
                            "{kind} offset 0x{offset:X} exceeds code size 0x{data_size:X}"
                        )
                    }
                }
            }
            MjoError::BytecodeSizeMismatch { declared, actual } => {
                write!(
                    f,
                    "MJO bytecode size mismatch: header declares {} bytes, file has {}",
                    declared, actual
                )
            }
            MjoError::Truncated => write!(f, "file truncated"),
            MjoError::Io(e) => write!(f, "I/O error: {}", e),
        }
    }
}
impl std::error::Error for MjoError {}
impl From<std::io::Error> for MjoError {
    fn from(e: std::io::Error) -> Self {
        MjoError::Io(e)
    }
}
impl MjoFile {
    pub fn parse(data: &[u8]) -> Result<Self, MjoError> {
        if data.len() < 0x1C + 4 {
            return Err(MjoError::TooSmall);
        }
        let magic_end = data[..16].iter().position(|&b| b == 0).unwrap_or(16);
        let magic = std::str::from_utf8(&data[..magic_end])
            .map_err(|_| MjoError::BadMagic("invalid UTF-8".into()))?
            .to_string();
        let encrypted = match magic.as_str() {
            "MajiroObjV1.000" | "MjPlainBytecode" => false,
            "MajiroObjX1.000" => true,
            _ => return Err(MjoError::BadMagic(magic)),
        };
        let main_offset = read_u32(data, 0x10);
        let line_count = read_u32(data, 0x14);
        let entry_count = read_u32(data, 0x18);
        if entry_count > 100_000 {
            return Err(MjoError::TooManyEntries(entry_count));
        }
        let entry_table_start: usize = 0x1C;
        let entry_table_size = (entry_count as usize)
            .checked_mul(8)
            .ok_or(MjoError::Truncated)?;
        let entry_table_end = entry_table_start
            .checked_add(entry_table_size)
            .ok_or(MjoError::Truncated)?;
        if entry_table_end + 4 > data.len() {
            return Err(MjoError::Truncated);
        }
        let mut entries = Vec::with_capacity(entry_count as usize);
        for i in 0..entry_count as usize {
            let off = entry_table_start + i * 8;
            entries
                .push(MjoEntry {
                    name_hash: read_u32(data, off),
                    offset: read_u32(data, off + 4),
                });
        }
        let data_size = read_u32(data, entry_table_end);
        let data_start = entry_table_end + 4;
        let data_end = data_start
            .checked_add(data_size as usize)
            .ok_or(MjoError::Truncated)?;
        // 参考 majiro_core.cpp:137：bytecode 必须恰好铺到文件末尾
        if data_end != data.len() {
            return Err(MjoError::BytecodeSizeMismatch {
                declared: data_end,
                actual: data.len(),
            });
        }
        // 0xFFFFFFFF 表示无入口脚本，仅普通入口需要落在 bytecode 范围内
        if main_offset != NO_MAIN_OFFSET && main_offset > data_size {
            return Err(MjoError::InvalidOffset {
                kind: "main",
                index: None,
                offset: main_offset,
                data_size,
            });
        }
        for (index, entry) in entries.iter().enumerate() {
            if entry.offset > data_size {
                return Err(MjoError::InvalidOffset {
                    kind: "entry",
                    index: Some(index),
                    offset: entry.offset,
                    data_size,
                });
            }
        }
        let mut payload = data[data_start..data_end].to_vec();
        if encrypted {
            x1_crypt(&mut payload);
        }
        Ok(MjoFile {
            magic,
            encrypted,
            main_offset,
            line_count,
            entry_count,
            entries,
            data: payload,
            data_size,
        })
    }
    pub fn has_main(&self) -> bool {
        self.main_offset != NO_MAIN_OFFSET
    }
}
fn read_u32(data: &[u8], offset: usize) -> u32 {
    if offset + 4 > data.len() {
        return 0;
    }
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}
pub fn read_u16(data: &[u8], offset: usize) -> u16 {
    if offset + 2 > data.len() {
        return 0;
    }
    u16::from_le_bytes([data[offset], data[offset + 1]])
}
pub fn read_sjis_string(data: &[u8], offset: usize) -> Option<(String, usize)> {
    if offset >= data.len() {
        return None;
    }
    let end = data[offset..].iter().position(|&b| b == 0)?;
    let bytes = &data[offset..offset + end];
    let (cow, _, had_errors) = encoding_rs::SHIFT_JIS.decode(bytes);
    if had_errors {
        Some((String::from_utf8_lossy(bytes).into_owned(), end + 1))
    } else {
        Some((cow.into_owned(), end + 1))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const V1: &[u8; 16] = b"MajiroObjV1.000\0";
    const X1: &[u8; 16] = b"MajiroObjX1.000\0";
    const PLAIN: &[u8; 16] = b"MjPlainBytecode\0";
    const CODE: &[u8] = &[0x00, 0x08, 0x04, 0x00, 0x00, 0x00, 0x2B, 0x08];
    fn fixture(
        signature: &[u8; 16],
        main: u32,
        entries: &[(u32, u32)],
        code: &[u8],
        encrypt: bool,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(signature);
        out.extend_from_slice(&main.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (hash, offset) in entries {
            out.extend_from_slice(&hash.to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        }
        out.extend_from_slice(&(code.len() as u32).to_le_bytes());
        let mut body = code.to_vec();
        if encrypt {
            x1_crypt(&mut body);
        }
        out.extend_from_slice(&body);
        out
    }
    #[test]
    fn accepts_v_x_and_plain_signatures() {
        for (signature, encrypt, magic) in [
            (V1, false, "MajiroObjV1.000"),
            (X1, true, "MajiroObjX1.000"),
            (PLAIN, false, "MjPlainBytecode"),
        ] {
            let bytes = fixture(signature, 0, &[(0x1D12_8F30, 0)], CODE, encrypt);
            let mjo = MjoFile::parse(&bytes).expect("signature accepted");
            assert_eq!(mjo.magic, magic);
            assert_eq!(mjo.encrypted, encrypt);
            assert_eq!(mjo.data, CODE);
            assert_eq!(mjo.main_offset, 0);
            assert_eq!(mjo.data_size as usize, CODE.len());
            assert_eq!(mjo.entries.len(), 1);
            assert!(mjo.has_main());
        }
    }
    #[test]
    fn accepts_absent_main_sentinel() {
        let bytes = fixture(PLAIN, NO_MAIN_OFFSET, &[(1, 0)], CODE, false);
        let mjo = MjoFile::parse(&bytes).expect("sentinel main accepted");
        assert_eq!(mjo.main_offset, 0xFFFF_FFFF);
        assert!(!mjo.has_main());
        assert_eq!(mjo.entries.len(), 1);
    }
    #[test]
    fn rejects_out_of_range_main_and_entries() {
        for main in [0xFFFF_FFFE, 0x1000] {
            let bytes = fixture(PLAIN, main, &[(1, 0)], CODE, false);
            assert!(matches!(
                MjoFile::parse(&bytes),
                Err(MjoError::InvalidOffset { kind: "main", index: None, .. })
            ));
        }
        let bytes = fixture(PLAIN, 0, &[(1, CODE.len() as u32 + 1)], CODE, false);
        assert!(matches!(
            MjoFile::parse(&bytes),
            Err(MjoError::InvalidOffset { kind: "entry", index: Some(0), .. })
        ));
    }
    #[test]
    fn rejects_inexact_bytecode_length() {
        let base = fixture(PLAIN, 0, &[(1, 0)], CODE, false);
        let truncated = &base[..base.len() - 1];
        assert!(matches!(
            MjoFile::parse(truncated),
            Err(MjoError::BytecodeSizeMismatch { actual, .. }) if actual == base.len() - 1
        ));
        let mut trailing = base.clone();
        trailing.push(0);
        assert!(matches!(
            MjoFile::parse(&trailing),
            Err(MjoError::BytecodeSizeMismatch { declared, .. }) if declared == base.len()
        ));
        assert!(matches!(
            MjoFile::parse(&base[..31]),
            Err(MjoError::TooSmall)
        ));
    }
    #[test]
    fn rejects_unknown_magic_and_oversized_entry_table() {
        let mut bytes = fixture(PLAIN, 0, &[], CODE, false);
        bytes[..16].copy_from_slice(b"MajiroObjQ1.000\0");
        assert!(matches!(MjoFile::parse(&bytes), Err(MjoError::BadMagic(_))));
        let mut bytes = fixture(PLAIN, 0, &[], CODE, false);
        bytes[0x18..0x1C].copy_from_slice(&100_001u32.to_le_bytes());
        assert!(matches!(
            MjoFile::parse(&bytes),
            Err(MjoError::TooManyEntries(100_001))
        ));
    }
}

