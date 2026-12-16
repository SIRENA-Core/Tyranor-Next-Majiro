//! 已验证的虚拟根目录。不把内嵌 DLL、脚本工作目录或无配套文本的旧脚本暴露给游戏。
use crate::installed::{Installed, Replacement, Row};
use formats::{archive::ArcIndex, remote::RemoteReader, script::MjoFile};
use std::{collections::HashMap, fs::File};
use vm::host::ScriptOperand;

struct Table {
    crc: u32,
    operands: HashMap<usize, ScriptOperand>,
}
pub struct Overlay {
    source: Installed<File>,
    pub on_script: Option<fn(&str, bool)>,
    volumes: Vec<ArcIndex>,
}
#[derive(Default)]
pub(crate) struct Tables {
    tables: HashMap<String, Table>,
}

impl Overlay {
    pub fn new(source: Installed<File>) -> Result<Self, String> {
        let reader = source.container();
        let mut names: Vec<String> = reader
            .lock()
            .map_err(|_| "EVB 读取锁失效")?
            .paths()
            .filter(|s| !s.contains('/') && s.ends_with(".arc"))
            .map(str::to_owned)
            .collect();
        names.sort_by_key(|name| {
            let stem = name.strip_suffix(".arc").unwrap_or(name);
            let rank = stem.strip_prefix("update").and_then(|s| {
                if s.is_empty() {
                    Some(0)
                } else {
                    s.parse::<u32>().ok()
                }
            });
            std::cmp::Reverse(rank)
        });
        let mut volumes = Vec::new();
        for name in names {
            volumes.push(ArcIndex::from_remote(reader.clone(), &name)?);
        }
        Ok(Self {
            source,
            volumes,
            on_script: None,
        })
    }
    pub fn env_dimensions(&self, parse: impl Fn(&str) -> Option<(u32, u32)>) -> Option<(u32, u32)> {
        for volume in &self.volumes {
            let mut names: Vec<_> = volume
                .entry_names()
                .filter(|s| s.ends_with(".env"))
                .collect();
            names.sort_unstable();
            for name in names {
                if let Some(data) = volume.find(name) {
                    if let Some(size) = parse(&String::from_utf8_lossy(&data)) {
                        return Some(size);
                    }
                }
            }
        }
        None
    }
    pub fn has_v3(&self) -> bool {
        self.volumes
            .iter()
            .any(|a| a.version() == formats::archive::ArcVersion::V3)
    }
    pub fn has_volumes(&self) -> bool {
        !self.volumes.is_empty()
    }
    pub(crate) fn resource(&self, name: &str) -> Option<Vec<u8>> {
        let key = name.to_lowercase();
        if key.ends_with(".mjo") || key.ends_with(".dll") || key.ends_with(".exe") {
            return None;
        }
        if !key.contains(['/', '\\']) {
            let source = self.source.container();
            if let Ok(size) = source.size_of(&key) {
                return source.read_at(&key, 0, u32::try_from(size).ok()?).ok();
            }
        }
        self.volumes.iter().find_map(|v| v.find(&key))
    }
    pub(crate) fn exists(&self, name: &str) -> bool {
        let key = name.to_lowercase();
        if key.ends_with(".mjo") {
            return self.source.scripts().binary_search(&key).is_ok();
        }
        if key.ends_with(".dll") || key.ends_with(".exe") {
            return false;
        }
        (!key.contains(['/', '\\']) && self.source.container().size_of(&key).is_ok())
            || self.volumes.iter().any(|v| v.find_name(&key).is_some())
    }
    pub(crate) fn script(&self, name: &str, cache: &mut Tables) -> Option<MjoFile> {
        let key = name.to_lowercase();
        if self.source.scripts().binary_search(&key).is_err() {
            if let Some(log) = self.on_script {
                log(name, false);
            }
            return None;
        }
        match self.source.script(&key) {
            Ok((script, rows)) => {
                let table = Table {
                    crc: formats::crypto::crc32(&script.data),
                    operands: operands(&script.data, rows),
                };
                if let Some(log) = self.on_script {
                    log(name, true);
                }
                cache.tables.insert(key, table);
                Some(script)
            }
            Err(e) => {
                eprintln!("[PATCH] 无法加载配套脚本 {name}: {e}");
                None
            }
        }
    }
}

impl Tables {
    pub(crate) fn operand(&self, name: &[u8], crc: u32, ip: usize) -> Option<&ScriptOperand> {
        let key = normalized_script_key(name);
        let table = self.tables.get(&key)?;
        if table.crc != crc {
            return None;
        }
        table.operands.get(&ip)
    }
}

fn normalized_script_key(name: &[u8]) -> String {
    let raw = name.split(|&b| b == 0).next().unwrap_or(name);
    let decoded = match std::str::from_utf8(raw) {
        Ok(s) => std::borrow::Cow::Borrowed(s),
        Err(_) => encoding_rs::SHIFT_JIS.decode(raw).0,
    };
    let leaf = decoded.rsplit(['/', '\\']).next().unwrap_or(&decoded);
    let stem = leaf.rsplit_once('.').map_or(leaf, |(stem, _)| stem);
    format!("{}.mjo", stem.to_lowercase())
}

fn operands(code: &[u8], rows: Vec<Row>) -> HashMap<usize, ScriptOperand> {
    let mut out = HashMap::new();
    for row in rows {
        let mut ip = row.code.start;
        match row.replacement {
            Replacement::Push(text) if !row.unchanged => {
                out.insert(ip, ScriptOperand::Push(text));
            }
            Replacement::Push(_) => {}
            Replacement::Text(lines) => {
                // 末段固定对应最后一条 text，保证之后的等待、语音等控制仍按原地址执行。
                let mut lines = lines.into_iter();
                for _ in 1..row.source_count {
                    let op = if lines.len() > 1 {
                        ScriptOperand::Text(vec![lines.next().unwrap()])
                    } else {
                        ScriptOperand::OmitLine
                    };
                    out.insert(ip, op);
                    ip += vm::instruction_size(code, ip).expect("已验证的 text") + 12;
                }
                out.insert(ip, ScriptOperand::Text(lines.collect()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_operand_normalizes_missing_extension_case_and_nul() {
        let mut tables = Tables::default();
        let mut ops = HashMap::new();
        ops.insert(0x12, ScriptOperand::Push("中文".into()));
        tables.tables.insert(
            "nar1_00.mjo".into(),
            Table {
                crc: 0x1234_5678,
                operands: ops,
            },
        );
        for query in [
            b"nar1_00".as_slice(),
            b"NAR1_00",
            b"nar1_00.MJO",
            b"nar1_00.mjo\0",
            b"dir/nar1_00",
        ] {
            assert!(
                matches!(
                    tables.operand(query, 0x1234_5678, 0x12),
                    Some(ScriptOperand::Push(s)) if s == "中文"
                ),
                "expected hit for {:?}",
                String::from_utf8_lossy(query)
            );
        }
        assert!(tables.operand(b"nar1_00", 0xDEAD_BEEF, 0x12).is_none());
        assert!(tables.operand(b"nar1_01", 0x1234_5678, 0x12).is_none());
    }
}
