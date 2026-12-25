use encoding_rs::{GBK, SHIFT_JIS};
use formats::save::{ComplexPayload, MssFile, SavFile, SerValue};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const SIDECAR_VERSION: u32 = 1;
const MAX_SIDECAR_FILES: usize = 256;
static SIDECAR_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 宿主私有目录中按存档内容 SHA-256 绑定的无损还原侧车。
/// 仅在至少有一个 UTF-8 字段被转码为 PC 编码时写入；不放入 `<游戏根目录>/savedata/`。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct SaveTextSidecar {
    pub version: u32,
    pub sav_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Vec<u8>>,
    /// `(从最新记录起 0-based 序号, 原始 UTF-8 字节)`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_records: Vec<(usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub globals: Vec<(usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thread_globals: Vec<(usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locals: Vec<(usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complex_globals: Vec<(usize, usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complex_thread_globals: Vec<(usize, usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complex_locals: Vec<(usize, usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system_values: Vec<(usize, Vec<u8>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complex_system_values: Vec<(usize, usize, Vec<u8>)>,
}

impl SaveTextSidecar {
    pub(crate) fn is_empty(&self) -> bool {
        self.description.is_none()
            && self.history_records.is_empty()
            && self.globals.is_empty()
            && self.thread_globals.is_empty()
            && self.locals.is_empty()
            && self.complex_globals.is_empty()
            && self.complex_thread_globals.is_empty()
            && self.complex_locals.is_empty()
            && self.system_values.is_empty()
            && self.complex_system_values.is_empty()
    }
}

pub(crate) fn is_zh_gbk_locale(locale: &str) -> bool {
    let norm = locale.trim().to_ascii_lowercase().replace('_', "-");
    norm == "zh"
        || norm == "zh-cn"
        || norm == "zh-hans"
        || norm == "zh-sg"
        || norm.starts_with("zh-cn-")
        || norm.starts_with("zh-hans-")
}

pub(crate) fn nul_trim(bytes: &[u8]) -> &[u8] {
    bytes.split(|byte| *byte == 0).next().unwrap_or(bytes)
}

pub(crate) fn decode_sjis(bytes: &[u8]) -> String {
    SHIFT_JIS.decode(bytes).0.into_owned()
}

/// 纯 Rust FIPS 180-4 SHA-256（小写 64 位 hex），零外部依赖。
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn sidecar_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join(format!("{hash}.json"))
}

pub(crate) fn load_sidecar(dir: Option<&Path>, disk_bytes: &[u8]) -> Option<SaveTextSidecar> {
    let dir = dir?;
    let hash = sha256_hex(disk_bytes);
    let path = sidecar_path(dir, &hash);
    let raw = std::fs::read(&path).ok()?;
    let sidecar: SaveTextSidecar = serde_json::from_slice(&raw).ok()?;
    if sidecar.version != SIDECAR_VERSION || sidecar.sav_hash != hash {
        return None;
    }
    Some(sidecar)
}

pub(crate) fn write_sidecar(dir: Option<&Path>, disk_bytes: &[u8], sidecar: &SaveTextSidecar) {
    let Some(dir) = dir else {
        return;
    };
    if sidecar.is_empty() {
        return;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let hash = sha256_hex(disk_bytes);
    let mut record = sidecar.clone();
    record.version = SIDECAR_VERSION;
    record.sav_hash = hash.clone();
    let Ok(json) = serde_json::to_vec(&record) else {
        return;
    };
    let target = sidecar_path(dir, &hash);
    let seq = SIDECAR_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{hash}.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(&json)?;
        f.flush()?;
        f.sync_all()?;
        drop(f);
        let renamed = std::fs::rename(&tmp, &target);
        #[cfg(windows)]
        let renamed = match renamed {
            Err(err)
                if target.exists()
                    && matches!(
                        err.kind(),
                        std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied
                    ) =>
            {
                std::fs::remove_file(&target).and_then(|()| std::fs::rename(&tmp, &target))
            }
            other => other,
        };
        renamed
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    prune_sidecar_dir(dir, MAX_SIDECAR_FILES);
}

pub(crate) fn prune_sidecar_dir(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.ends_with(".json") || !path.is_file() {
                return None;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((modified, path))
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|(modified, _)| *modified);
    let to_remove = files.len().saturating_sub(max_files);
    for (_, path) in files.into_iter().take(to_remove) {
        let _ = std::fs::remove_file(path);
    }
}

fn gbk_semantic_fallback(ch: char) -> Option<char> {
    match ch {
        '・' => Some('·'),
        '〜' => Some('～'),
        '−' => Some('－'),
        '―' | '─' => Some('—'),
        _ => None,
    }
}

/// 将 UTF-8 文本编码为 PC 磁盘字节：
/// - `use_gbk == true`：用 GBK（先试原字符，再试语义等价字符，最后用 `?`）；
/// - `use_gbk == false`：若全文可无损编为 CP932 则用 CP932，否则改用 GBK（避免在 `ja` 模式重写含中文历史/标题的存档时把中文变成 `???`）。
pub(crate) fn encode_pc_text(text: &str, use_gbk: bool) -> Vec<u8> {
    if !use_gbk {
        let (encoded, _, had_unmappable) = SHIFT_JIS.encode(text);
        if !had_unmappable {
            return encoded.into_owned().into_iter().filter(|&b| b != 0).collect();
        }
    }
    encode_gbk_with_fallback(text)
}

fn encode_gbk_with_fallback(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut ch_buf = [0u8; 4];
    for ch in text.chars() {
        if ch == '\0' {
            continue;
        }
        if ch.is_ascii() {
            out.push(ch as u8);
            continue;
        }
        let s = ch.encode_utf8(&mut ch_buf);
        let (encoded, _, had_unmappable) = GBK.encode(s);
        if !had_unmappable {
            out.extend_from_slice(&encoded);
            continue;
        }
        if let Some(alt) = gbk_semantic_fallback(ch) {
            let s_alt = alt.encode_utf8(&mut ch_buf);
            let (alt_enc, _, alt_unmappable) = GBK.encode(s_alt);
            if !alt_unmappable {
                out.extend_from_slice(&alt_enc);
                continue;
            }
        }
        out.push(b'?');
    }
    out
}

pub(crate) fn encode_pc_description_slice(raw: &[u8], use_gbk: bool) -> (Vec<u8>, Option<Vec<u8>>) {
    let trimmed = nul_trim(raw);
    if let Some(text) = crate::text::unicode_override_text(trimmed) {
        let target_gbk = use_gbk || SHIFT_JIS.encode(text).2;
        let mut out = Vec::with_capacity(127);
        let mut ch_buf = [0u8; 4];
        for ch in text.chars() {
            if ch == '\0' {
                continue;
            }
            if ch.is_ascii() {
                if out.len() + 1 > 127 {
                    break;
                }
                out.push(ch as u8);
                continue;
            }
            let piece_vec: Vec<u8> = if target_gbk {
                let s = ch.encode_utf8(&mut ch_buf);
                let (encoded, _, unmappable) = GBK.encode(s);
                if !unmappable {
                    encoded.into_owned()
                } else if let Some(alt) = gbk_semantic_fallback(ch) {
                    let s_alt = alt.encode_utf8(&mut ch_buf);
                    let (alt_enc, _, alt_unmappable) = GBK.encode(s_alt);
                    if !alt_unmappable {
                        alt_enc.into_owned()
                    } else {
                        vec![b'?']
                    }
                } else {
                    vec![b'?']
                }
            } else {
                let s = ch.encode_utf8(&mut ch_buf);
                let (encoded, _, unmappable) = SHIFT_JIS.encode(s);
                if !unmappable {
                    encoded.into_owned()
                } else {
                    vec![b'?']
                }
            };
            if out.len() + piece_vec.len() > 127 {
                break;
            }
            out.extend_from_slice(&piece_vec);
        }
        return (out, Some(trimmed.to_vec()));
    }
    (trimmed[..trimmed.len().min(127)].to_vec(), None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextEncodingGuess {
    GbkStrong,
    GbkWeak,
    SjisStrong,
    SjisWeak,
    Ambiguous,
}

fn is_halfwidth_katakana(ch: char) -> bool {
    ('\u{FF61}'..='\u{FF9F}').contains(&ch)
}

fn can_take_dakuten(ch: char) -> bool {
    matches!(
        ch,
        '\u{FF76}'..='\u{FF84}' | '\u{FF8A}'..='\u{FF8E}' | '\u{FF73}'
    )
}

fn can_take_handakuten(ch: char) -> bool {
    matches!(ch, '\u{FF8A}'..='\u{FF8E}')
}

fn is_valid_halfwidth_katakana_word(sjis: &str) -> bool {
    let chars: Vec<char> = sjis.chars().filter(|c| !c.is_ascii()).collect();
    if chars.is_empty() || !chars.iter().all(|&c| is_halfwidth_katakana(c)) {
        return false;
    }
    let mut has_mark = false;
    for i in 0..chars.len() {
        let ch = chars[i];
        if ch == '\u{FF9E}' {
            if i == 0 || !can_take_dakuten(chars[i - 1]) {
                return false;
            }
            has_mark = true;
        } else if ch == '\u{FF9F}' {
            if i == 0 || !can_take_handakuten(chars[i - 1]) {
                return false;
            }
            has_mark = true;
        }
    }
    has_mark
}

/// 按 GBK 双字节切分，统计 GB2312 区与首字节 0x81..=0xA0 扩展区（GBK/3）的字符数。
fn count_gb2312_and_ext_pairs(bytes: &[u8]) -> (usize, usize) {
    let (mut gb2312, mut ext) = (0usize, 0usize);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] < 0x80 {
            i += 1;
            continue;
        }
        let Some(&next) = bytes.get(i + 1) else {
            break;
        };
        if bytes[i] <= 0xA0 {
            ext += 1;
        } else if (0xA1..=0xF7).contains(&bytes[i]) && next >= 0xA1 {
            gb2312 += 1;
        }
        i += 2;
    }
    (gb2312, ext)
}

fn count_gb2312_level1_pairs(bytes: &[u8]) -> (usize, usize) {
    let mut level1 = 0usize;
    let mut ext_cjk = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            i += 1;
            continue;
        }
        let Some(&next) = bytes.get(i + 1) else {
            break;
        };
        if (0xB0..=0xD7).contains(&b) && (0xA1..=0xFE).contains(&next) {
            level1 += 1;
        } else if (0x81..=0xFE).contains(&b) && (0x40..=0xFE).contains(&next) && next != 0x7F {
            ext_cjk += 1;
        }
        i += 2;
    }
    (level1, ext_cjk)
}

/// 改进的无侧车编码启发式：
/// 1. 仅严格 GBK 合法 -> `GbkStrong`；仅严格 CP932 合法 -> `SjisStrong`；
/// 2. 两者均合法时：识别含有效浊音/半浊音的纯半角片假名（如 `ﾊﾟﾊﾟ`）为 `SjisStrong`，
///    再综合假名/日文标点、非自然半角片假名惩罚与 GB2312 一级汉字/中文标点特征打分。
pub(crate) fn classify_non_utf8(bytes: &[u8]) -> TextEncodingGuess {
    let bytes = nul_trim(bytes);
    if bytes.is_empty() || bytes.is_ascii() {
        return TextEncodingGuess::SjisWeak;
    }
    let strict_gbk = GBK.decode_without_bom_handling_and_without_replacement(bytes);
    let strict_sjis = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(bytes);
    match (strict_gbk, strict_sjis) {
        (Some(_), None) => TextEncodingGuess::GbkStrong,
        (None, Some(_)) => TextEncodingGuess::SjisStrong,
        (None, None) => TextEncodingGuess::SjisWeak,
        (Some(gbk_str), Some(sjis_str)) => {
            if is_valid_halfwidth_katakana_word(&sjis_str) {
                return TextEncodingGuess::SjisStrong;
            }
            // 简体中文几乎都落在 GB2312 区；CP932 汉字的首字节 0x81..=0x9F 按 GBK 解释时
            // 只会得到扩展区僻字。连续汉字、几乎没有假名的 CP932 文本据此判定。
            let (gb2312, ext) = count_gb2312_and_ext_pairs(bytes);
            if ext >= 3 && ext > gb2312 * 3 {
                return TextEncodingGuess::SjisStrong;
            }
            let mut sjis_score: i32 = 0;
            let sjis_chars: Vec<char> = sjis_str.chars().collect();
            for (idx, &ch) in sjis_chars.iter().enumerate() {
                if ch.is_ascii() {
                    continue;
                }
                if ('\u{3040}'..='\u{309F}').contains(&ch) || ('\u{30A0}'..='\u{30FF}').contains(&ch)
                {
                    sjis_score += 3;
                } else if matches!(ch, '「' | '」' | '『' | '』' | '、' | '。' | '…' | '・' | '〜')
                {
                    sjis_score += 2;
                } else if is_halfwidth_katakana(ch) {
                    let paired = (ch == '\u{FF9E}' && idx > 0 && can_take_dakuten(sjis_chars[idx - 1]))
                        || (ch == '\u{FF9F}' && idx > 0 && can_take_handakuten(sjis_chars[idx - 1]))
                        || (idx + 1 < sjis_chars.len()
                            && ((sjis_chars[idx + 1] == '\u{FF9E}' && can_take_dakuten(ch))
                                || (sjis_chars[idx + 1] == '\u{FF9F}' && can_take_handakuten(ch))));
                    if !paired {
                        sjis_score -= 4;
                    }
                }
            }

            let (gb2312_l1, _ext) = count_gb2312_level1_pairs(bytes);
            let mut gbk_score: i32 = (gb2312_l1 as i32) * 3;
            for ch in gbk_str.chars() {
                if ch.is_ascii() {
                    continue;
                }
                if matches!(ch, '，' | '。' | '！' | '？' | '：' | '“' | '”' | '（' | '）' | '、' | '《' | '》' | '—')
                {
                    gbk_score += 2;
                } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
                    gbk_score += 1;
                } else if !('\u{3000}'..='\u{303F}').contains(&ch)
                    && !('\u{FF00}'..='\u{FFEF}').contains(&ch)
                {
                    gbk_score -= 2;
                }
            }

            if gbk_score >= sjis_score + 4 && gbk_score >= 4 {
                TextEncodingGuess::GbkStrong
            } else if sjis_score >= gbk_score + 3 && sjis_score >= 3 {
                TextEncodingGuess::SjisStrong
            } else if gbk_score > sjis_score && gbk_score >= 2 {
                TextEncodingGuess::GbkWeak
            } else if sjis_score > gbk_score {
                TextEncodingGuess::SjisWeak
            } else {
                TextEncodingGuess::Ambiguous
            }
        }
    }
}

fn should_decode_as_gbk(
    bytes: &[u8],
    prefer_gbk: bool,
    save_bias: Option<bool>,
    conservative: bool,
) -> bool {
    match classify_non_utf8(bytes) {
        TextEncodingGuess::GbkStrong => true,
        TextEncodingGuess::SjisStrong | TextEncodingGuess::SjisWeak => false,
        TextEncodingGuess::GbkWeak => {
            if conservative {
                save_bias == Some(true)
            } else {
                save_bias != Some(false) && (prefer_gbk || save_bias == Some(true))
            }
        }
        TextEncodingGuess::Ambiguous => {
            if conservative {
                false
            } else {
                save_bias == Some(true) || (save_bias.is_none() && prefer_gbk)
            }
        }
    }
}

fn looks_like_resource_filename(bytes: &[u8]) -> bool {
    let lower: Vec<u8> = nul_trim(bytes).iter().map(|b| b.to_ascii_lowercase()).collect();
    for ext in [
        b".mjo".as_slice(),
        b".rct",
        b".rc8",
        b".ogg",
        b".wav",
        b".mpg",
        b".cfg",
        b".env",
        b".arc",
        b".sav",
        b".mss",
        b".ttf",
    ] {
        if lower.ends_with(ext) {
            return true;
        }
    }
    false
}

pub(crate) fn decode_save_text(raw: &[u8], prefer_gbk: bool, save_bias: Option<bool>) -> String {
    let raw = nul_trim(raw);
    if let Some(text) = crate::text::unicode_override_text(raw) {
        return text.to_owned();
    }
    if should_decode_as_gbk(raw, prefer_gbk, save_bias, false) {
        if let Some(decoded) = GBK.decode_without_bom_handling_and_without_replacement(raw) {
            return decoded.into_owned();
        }
    }
    decode_sjis(raw)
}

fn parse_history_records_from_end(blob: &[u8]) -> Option<Vec<Vec<u8>>> {
    if blob.len() < 3 {
        return Some(Vec::new());
    }
    let mut records = Vec::new();
    let mut cursor = blob.len();
    while cursor >= 3 {
        let total = u16::from_le_bytes([blob[cursor - 2], blob[cursor - 1]]) as usize;
        if total == 0 {
            break;
        }
        if total < 3 || total > cursor || blob[cursor - 3] != 0 {
            return None;
        }
        records.push(blob[cursor - total..cursor - 3].to_vec());
        cursor -= total;
    }
    Some(records)
}

fn rebuild_history_buf_from_end(target_len: usize, records_from_end: &[Vec<u8>]) -> Vec<u8> {
    let mut rebuilt = vec![0u8; target_len];
    for payload in records_from_end.iter().rev() {
        let trimmed = nul_trim(payload);
        let total = trimmed.len().saturating_add(3);
        if total > rebuilt.len() || total > usize::from(u16::MAX) {
            continue;
        }
        let keep = rebuilt.len() - total;
        rebuilt.copy_within(total.., 0);
        rebuilt[keep..keep + trimmed.len()].copy_from_slice(trimmed);
        rebuilt[keep + trimmed.len()] = 0;
        let end = rebuilt.len();
        rebuilt[end - 2..].copy_from_slice(&(total as u16).to_le_bytes());
    }
    rebuilt
}

/// 扫描单个存档的 description 与 history_buf，判断该存档整体的中/日文倾向。
pub(crate) fn compute_save_gbk_bias(save: &SavFile) -> Option<bool> {
    let mut gbk_strong = 0usize;
    let mut sjis_strong = 0usize;
    let mut vote = |bytes: &[u8]| {
        let trimmed = nul_trim(bytes);
        if trimmed.is_empty()
            || trimmed.is_ascii()
            || crate::text::unicode_override_text(trimmed).is_some()
        {
            return;
        }
        match classify_non_utf8(trimmed) {
            TextEncodingGuess::GbkStrong => gbk_strong += 1,
            TextEncodingGuess::SjisStrong => sjis_strong += 1,
            _ => {}
        }
    };
    vote(&save.header.description);
    if let Some(records) = parse_history_records_from_end(&save.header.text_state_blob) {
        for rec in &records {
            vote(rec);
        }
    }
    if gbk_strong > sjis_strong {
        Some(true)
    } else if sjis_strong > gbk_strong {
        Some(false)
    } else {
        None
    }
}

fn utf8_needs_gbk(bytes: &[u8]) -> bool {
    crate::text::unicode_override_text(nul_trim(bytes))
        .is_some_and(|text| SHIFT_JIS.encode(text).2)
}

fn ser_values_need_gbk(values: &[SerValue]) -> bool {
    values.iter().any(|v| match v {
        SerValue::String(b) => utf8_needs_gbk(b),
        SerValue::Complex(c) => c.entries.iter().flatten().any(|e| utf8_needs_gbk(e)),
        _ => false,
    })
}

pub(crate) fn prepare_sav_for_disk(save: &mut SavFile, use_gbk: bool) -> SaveTextSidecar {
    let history_records_parsed = parse_history_records_from_end(&save.header.text_state_blob);
    let effective_gbk = use_gbk
        || compute_save_gbk_bias(save) == Some(true)
        || utf8_needs_gbk(&save.header.description)
        || history_records_parsed
            .as_ref()
            .is_some_and(|recs| recs.iter().any(|r| utf8_needs_gbk(r)))
        || ser_values_need_gbk(&save.globals)
        || ser_values_need_gbk(&save.thread_globals)
        || ser_values_need_gbk(&save.locals);
    prepare_sav_for_disk_as(save, effective_gbk)
}

/// 按已确定的编码写盘，不再根据存档内容推断。
pub(crate) fn prepare_sav_for_disk_as(save: &mut SavFile, effective_gbk: bool) -> SaveTextSidecar {
    let mut sidecar = SaveTextSidecar::default();
    let history_records_parsed = parse_history_records_from_end(&save.header.text_state_blob);

    let (encoded_desc, orig_desc) =
        encode_pc_description_slice(&save.header.description, effective_gbk);
    if let Some(orig) = orig_desc {
        let mut out = [0u8; 128];
        let len = encoded_desc.len().min(127);
        out[..len].copy_from_slice(&encoded_desc[..len]);
        save.header.description = out;
        sidecar.description = Some(orig);
    }

    if let Some(mut records) = history_records_parsed {
        let mut any_changed = false;
        for (idx, payload) in records.iter_mut().enumerate() {
            if let Some(text) = crate::text::unicode_override_text(payload) {
                sidecar.history_records.push((idx, payload.clone()));
                *payload = encode_pc_text(text, effective_gbk);
                any_changed = true;
            }
        }
        if any_changed {
            save.header.text_state_blob =
                rebuild_history_buf_from_end(save.header.text_state_blob.len(), &records);
        }
    }

    encode_ser_values_for_disk(
        &mut save.globals,
        effective_gbk,
        &mut sidecar.globals,
        &mut sidecar.complex_globals,
    );
    encode_ser_values_for_disk(
        &mut save.thread_globals,
        effective_gbk,
        &mut sidecar.thread_globals,
        &mut sidecar.complex_thread_globals,
    );
    encode_ser_values_for_disk(
        &mut save.locals,
        effective_gbk,
        &mut sidecar.locals,
        &mut sidecar.complex_locals,
    );

    sidecar
}

pub(crate) fn prepare_mss_for_disk(system: &mut MssFile, use_gbk: bool) -> SaveTextSidecar {
    let mut sidecar = SaveTextSidecar::default();
    encode_ser_values_for_disk(
        &mut system.values,
        use_gbk,
        &mut sidecar.system_values,
        &mut sidecar.complex_system_values,
    );
    sidecar
}

fn encode_ser_values_for_disk(
    values: &mut [SerValue],
    use_gbk: bool,
    str_log: &mut Vec<(usize, Vec<u8>)>,
    complex_log: &mut Vec<(usize, usize, Vec<u8>)>,
) {
    for (slot_idx, value) in values.iter_mut().enumerate() {
        match value {
            SerValue::String(bytes) => {
                if let Some(text) = crate::text::unicode_override_text(bytes) {
                    str_log.push((slot_idx, bytes.to_vec()));
                    let mut encoded = encode_pc_text(text, use_gbk);
                    if bytes.ends_with(&[0]) {
                        encoded.push(0);
                    }
                    *bytes = Arc::from(encoded);
                }
            }
            SerValue::Complex(complex) => {
                let any_utf8 = complex
                    .entries
                    .iter()
                    .flatten()
                    .any(|entry| crate::text::unicode_override_text(entry).is_some());
                if any_utf8 {
                    let entries = complex
                        .entries
                        .iter()
                        .enumerate()
                        .map(|(entry_idx, opt)| {
                            opt.as_ref().map(|entry| {
                                if let Some(text) = crate::text::unicode_override_text(entry) {
                                    complex_log.push((slot_idx, entry_idx, entry.to_vec()));
                                    let mut encoded = encode_pc_text(text, use_gbk);
                                    if entry.ends_with(&[0]) {
                                        encoded.push(0);
                                    }
                                    Arc::from(encoded)
                                } else {
                                    Arc::clone(entry)
                                }
                            })
                        })
                        .collect();
                    *complex = Arc::new(ComplexPayload {
                        dims: complex.dims,
                        entries,
                    });
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn restore_sav_from_disk(
    save: &mut SavFile,
    sidecar: Option<&SaveTextSidecar>,
    prefer_gbk: bool,
) {
    if let Some(sc) = sidecar {
        if let Some(orig_desc) = &sc.description {
            let mut out = [0u8; 128];
            let len = orig_desc.len().min(127);
            out[..len].copy_from_slice(&orig_desc[..len]);
            save.header.description = out;
        }
        if !sc.history_records.is_empty() {
            if let Some(mut records) = parse_history_records_from_end(&save.header.text_state_blob) {
                for (idx, orig) in &sc.history_records {
                    if let Some(slot) = records.get_mut(*idx) {
                        *slot = orig.clone();
                    }
                }
                save.header.text_state_blob =
                    rebuild_history_buf_from_end(save.header.text_state_blob.len(), &records);
            }
        }
        apply_sidecar_ser_values(&mut save.globals, &sc.globals, &sc.complex_globals);
        apply_sidecar_ser_values(
            &mut save.thread_globals,
            &sc.thread_globals,
            &sc.complex_thread_globals,
        );
        apply_sidecar_ser_values(&mut save.locals, &sc.locals, &sc.complex_locals);
        return;
    }

    // 无侧车（来自 PC 或卸载重装）：使用带上下文倾向的改进启发式。
    // 无论 zh 还是 ja 模式，均还原历史中的 GBK 中文记录，保证切回 ja 仍可正常显示历史。
    let save_bias = compute_save_gbk_bias(save);
    if let Some(mut records) = parse_history_records_from_end(&save.header.text_state_blob) {
        let mut any_changed = false;
        for payload in records.iter_mut() {
            if crate::text::unicode_override_text(payload).is_none()
                && should_decode_as_gbk(payload, prefer_gbk, save_bias, false)
            {
                if let Some(decoded) = GBK.decode_without_bom_handling_and_without_replacement(payload) {
                    *payload = decoded.into_owned().into_bytes();
                    any_changed = true;
                }
            }
        }
        if any_changed {
            save.header.text_state_blob =
                rebuild_history_buf_from_end(save.header.text_state_blob.len(), &records);
        }
    }

    // 字符串变量仅在有高把握且非资源文件名时转为 UTF-8，无把握时保留原字节。
    if prefer_gbk || save_bias == Some(true) {
        decode_ser_values_heuristic(&mut save.globals, prefer_gbk, save_bias);
        decode_ser_values_heuristic(&mut save.thread_globals, prefer_gbk, save_bias);
        decode_ser_values_heuristic(&mut save.locals, prefer_gbk, save_bias);
    }
}

pub(crate) fn restore_mss_from_disk(
    system: &mut MssFile,
    sidecar: Option<&SaveTextSidecar>,
    prefer_gbk: bool,
) {
    if let Some(sc) = sidecar {
        apply_sidecar_ser_values(
            &mut system.values,
            &sc.system_values,
            &sc.complex_system_values,
        );
        return;
    }
    if prefer_gbk {
        decode_ser_values_heuristic(&mut system.values, true, None);
    }
}

fn apply_sidecar_ser_values(
    values: &mut [SerValue],
    str_log: &[(usize, Vec<u8>)],
    complex_log: &[(usize, usize, Vec<u8>)],
) {
    for (slot_idx, orig) in str_log {
        if let Some(SerValue::String(bytes)) = values.get_mut(*slot_idx) {
            *bytes = Arc::from(orig.as_slice());
        }
    }
    for (slot_idx, entry_idx, orig) in complex_log {
        if let Some(SerValue::Complex(complex)) = values.get_mut(*slot_idx) {
            if *entry_idx < complex.entries.len() {
                let mut entries = complex.entries.clone();
                entries[*entry_idx] = Some(Arc::from(orig.as_slice()));
                *complex = Arc::new(ComplexPayload {
                    dims: complex.dims,
                    entries,
                });
            }
        }
    }
}

fn decode_ser_values_heuristic(
    values: &mut [SerValue],
    prefer_gbk: bool,
    save_bias: Option<bool>,
) {
    let decode_entry = |bytes: &[u8]| -> Option<Arc<[u8]>> {
        let trimmed = nul_trim(bytes);
        if trimmed.is_empty()
            || trimmed.is_ascii()
            || crate::text::unicode_override_text(trimmed).is_some()
            || looks_like_resource_filename(trimmed)
        {
            return None;
        }
        if !should_decode_as_gbk(trimmed, prefer_gbk, save_bias, true) {
            return None;
        }
        let decoded = GBK.decode_without_bom_handling_and_without_replacement(trimmed)?;
        let mut out = decoded.into_owned().into_bytes();
        if bytes.ends_with(&[0]) {
            out.push(0);
        }
        Some(Arc::from(out))
    };
    for value in values.iter_mut() {
        match value {
            SerValue::String(bytes) => {
                if let Some(decoded) = decode_entry(bytes) {
                    *bytes = decoded;
                }
            }
            SerValue::Complex(complex) => {
                let mut changed = false;
                let entries: Vec<Option<Arc<[u8]>>> = complex
                    .entries
                    .iter()
                    .map(|opt| {
                        opt.as_ref().map(|entry| {
                            if let Some(decoded) = decode_entry(entry) {
                                changed = true;
                                decoded
                            } else {
                                Arc::clone(entry)
                            }
                        })
                    })
                    .collect();
                if changed {
                    *complex = Arc::new(ComplexPayload {
                        dims: complex.dims,
                        entries,
                    });
                }
            }
            _ => {}
        }
    }
}
