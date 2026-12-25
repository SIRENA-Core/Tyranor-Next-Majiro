//! 字符替换型汉化的显示层还原。脚本字节、资源名、比较和存档都保持原样，只在绘字前换字。
use formats::char_table;
use std::{collections::HashMap, fs, io::Read, path::Path};

/// 导入表位于主程序的常规节内；封包程序可能很大，只读开头。
const MAX_EXE_HEAD: u64 = 16 * 1024 * 1024;
const MAX_DLL: u64 = 8 * 1024 * 1024;
const ZERO_WIDTH_SPACE: char = '\u{200B}';

pub struct CharRestore {
    map: HashMap<char, char>,
}

fn is_kana(ch: char) -> bool {
    matches!(ch, '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30FA}')
}

fn read_limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path).ok()?.take(limit).read_to_end(&mut data).ok()?;
    Some(data)
}

impl CharRestore {
    pub fn new(table: Vec<(char, char)>) -> Self {
        Self {
            map: table.into_iter().collect(),
        }
    }

    /// 顶层 EXE 的导入表引用了同目录 DLL，且 DLL 内有可校验的对照表时返回还原器。
    /// 不看游戏名、文件名或哈希；没有或结构不符返回 `None`。
    pub fn detect(root: &Path) -> Option<Self> {
        let mut files: Vec<_> = fs::read_dir(root)
            .ok()?
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| (entry.file_name().to_string_lossy().to_lowercase(), entry.path()))
            .collect();
        files.sort();
        for (_, exe) in files.iter().filter(|(name, _)| name.ends_with(".exe")) {
            let Some(head) = read_limited(exe, MAX_EXE_HEAD) else {
                continue;
            };
            for module in char_table::imported_modules(&head) {
                let module = module.to_lowercase();
                let Some((_, dll)) = files.iter().find(|(name, _)| *name == module) else {
                    continue;
                };
                if fs::metadata(dll).map_or(true, |meta| meta.len() > MAX_DLL) {
                    continue;
                }
                let table = read_limited(dll, MAX_DLL).and_then(|data| char_table::parse(&data));
                if let Some(table) = table {
                    return Some(Self::new(table));
                }
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// 返回应显示的文字；没有可替换的字符时返回 `None`，由调用方按原文绘制。
    ///
    /// 对照表只收录译文用到的字符。文字里出现表外假名，说明这一段是没有汉化的日文，
    /// 整段保留，避免把其中的汉字错换成别的字。
    pub fn restore(&self, text: &str) -> Option<String> {
        let mut found = false;
        for ch in text.chars() {
            if self.map.contains_key(&ch) {
                found = true;
            } else if is_kana(ch) {
                return None;
            }
        }
        found.then(|| {
            text.chars()
                .map(|ch| self.map.get(&ch).copied().unwrap_or(ch))
                .filter(|&ch| ch != ZERO_WIDTH_SPACE)
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use formats::char_table::fixture;

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("majiro-char-restore-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detection_requires_imported_sibling_with_valid_table() {
        let dir = temp("detect");
        let detect = || CharRestore::detect(&dir);
        assert!(detect().is_none());
        // 有 DLL，但没有主程序引用它。
        fs::write(dir.join("PATCH.dll"), fixture::dll(&fixture::pairs())).unwrap();
        assert!(detect().is_none());
        fs::write(dir.join("a.exe"), b"MZ broken").unwrap();
        fs::write(dir.join("other.exe"), fixture::exe("missing.dll")).unwrap();
        assert!(detect().is_none());
        fs::write(dir.join("game.exe"), fixture::exe("Patch.dll")).unwrap();
        assert_eq!(detect().unwrap().len(), fixture::pairs().len());
        // 结构不符或损坏时回退。
        fs::write(dir.join("PATCH.dll"), fixture::exe("x.dll")).unwrap();
        assert!(detect().is_none());
        let mut damaged = fixture::dll(&fixture::pairs());
        damaged.truncate(0x820);
        fs::write(dir.join("PATCH.dll"), damaged).unwrap();
        assert!(detect().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restores_display_text_and_keeps_untranslated_japanese() {
        let map = CharRestore::new(vec![('亜', '你'), ('唖', '好'), ('娃', ZERO_WIDTH_SPACE), ('の', '的')]);
        assert_eq!(map.restore("亜唖！１２").as_deref(), Some("你好！１２"));
        assert_eq!(map.restore("亜娃唖").as_deref(), Some("你好"));
        assert_eq!(map.restore("亜の唖").as_deref(), Some("你的好"));
        // 表外假名：整段是日文原文。
        assert_eq!(map.restore("亜です"), None);
        assert_eq!(map.restore("亜テスト"), None);
        assert_eq!(map.restore("ABC 123"), None);
        assert_eq!(map.restore(""), None);
    }
}
