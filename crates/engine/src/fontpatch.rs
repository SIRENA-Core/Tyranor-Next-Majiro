use encoding_rs::{GBK, SHIFT_JIS, UTF_8};
use std::collections::HashMap;

pub const MAX_HOOK_BYTES: usize = 65536;
pub const MIN_FONT_BYTES: usize = 12;
pub const MAX_FONT_BYTES: usize = 32 * 1024 * 1024;
pub const BOLD_WEIGHT_THRESHOLD: u16 = 600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPatch {
    pub family: String,
    pub font_file: String,
    pub weight: u16,
}

impl FontPatch {
    pub fn bold(&self) -> bool {
        weight_is_bold(self.weight)
    }

    pub fn validate_font_bytes(&self, bytes: &[u8]) -> Result<(), String> {
        validate_ttf_bytes(bytes, &self.font_file)
    }
}

/// Matches `PcFontTypography.resolve`: bold requests clamp to at least 700,
/// and weights >= 600 select the bold face on pre-API-28 Android.
pub fn weight_is_bold(weight: u16) -> bool {
    weight >= BOLD_WEIGHT_THRESHOLD
}

pub fn resolve_weight(weight: u16, bold_requested: bool) -> u16 {
    if bold_requested {
        weight.max(700)
    } else {
        weight
    }
}

pub fn style_is_bold(weight: u16, bold_requested: bool) -> bool {
    weight_is_bold(resolve_weight(weight, bold_requested))
}

fn decode_hook(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() >= 2
        && ((bytes[0] == 0xFF && bytes[1] == 0xFE)
            || (bytes[0] == 0xFE && bytes[1] == 0xFF))
    {
        let little_endian = bytes[0] == 0xFF;
        let body = &bytes[2..];
        if body.len() % 2 != 0 {
            return Err(
                "Cannot read PC font patch hook.ini: truncated UTF-16 input".to_string(),
            );
        }
        let units = body.chunks_exact(2).map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        });
        let text = char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| {
                "Cannot read PC font patch hook.ini: invalid UTF-16".to_string()
            })?;
        return Ok(text);
    }
    for encoding in [UTF_8, SHIFT_JIS, GBK] {
        if let Some(text) = encoding
            .decode_without_bom_handling_and_without_replacement(bytes)
        {
            return Ok(text.into_owned());
        }
    }
    Err("Cannot read PC font patch hook.ini: unsupported text encoding".to_string())
}

fn required<'a>(
    values: &'a HashMap<String, String>,
    key: &str,
) -> Result<&'a str, String> {
    match values.get(&format!("font.{key}")) {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(format!("PC font patch missing {key}")),
    }
}

fn number(values: &HashMap<String, String>, key: &str) -> Result<u32, String> {
    let value = required(values, key)?;
    if !(1..=4).contains(&value.len())
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(format!("PC font patch invalid {key}"));
    }
    value.parse::<u32>().map_err(|_| format!("PC font patch invalid {key}"))
}

pub fn parse_hook(bytes: &[u8]) -> Result<Option<FontPatch>, String> {
    if bytes.len() > MAX_HOOK_BYTES {
        return Err("PC font patch hook.ini exceeds 64 KiB".to_string());
    }
    let text = decode_hook(bytes)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut values = HashMap::new();
    let mut section = String::new();
    let mut duplicates = false;
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_lowercase();
            continue;
        }
        let Some(split) = line.find('=') else {
            continue;
        };
        if split < 1 {
            continue;
        }
        let key = format!(
            "{section}.{}",
            line[..split].trim().to_lowercase()
        );
        let mut value = line[split + 1..].trim();
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = &value[1..value.len() - 1];
        }
        if values.insert(key, value.to_string()).is_some() {
            duplicates = true;
        }
    }
    let dll = values.get("global.loaddll");
    if !dll.is_some_and(|dll| dll.eq_ignore_ascii_case("FONTCHANGER.dll")) {
        return Ok(None);
    }
    if duplicates {
        return Err("Duplicate PC font patch setting".to_string());
    }
    if number(&values, "charset")? != 128 {
        return Err(
            "This PC font patch profile requires CHARSET=128 (CP932)".to_string(),
        );
    }
    for flag in ["a", "ia", "w"] {
        if number(&values, flag)? != 1 {
            return Err(format!("Unsupported FONTCHANGER mode: {flag}"));
        }
    }
    if number(&values, "iw")? != 0
        || number(&values, "heightscalefactor")? != 100
        || number(&values, "widthscalefactor")? != 100
    {
        return Err("Unsupported FONTCHANGER wide/scale profile".to_string());
    }
    let file = required(&values, "fontfilename")?.replace('\\', "/");
    if file.chars().count() > 240
        || file.starts_with('/')
        || file.contains(':')
        || file.contains('\0')
        || !file.to_lowercase().ends_with(".ttf")
    {
        return Err("PC patch font must be a relative TTF file".to_string());
    }
    for part in file.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("PC patch font path escapes the game directory".to_string());
        }
    }
    if file
        .chars()
        .any(|ch| (ch as u32) < 32 || (ch as u32) == 127)
    {
        return Err("PC patch font path control character".to_string());
    }
    let family = required(&values, "fontname")?;
    if family.chars().count() > 128 {
        return Err("PC patch font family length".to_string());
    }
    let weight = number(&values, "weight")?;
    if !(100..=900).contains(&weight) {
        return Err("PC patch font weight".to_string());
    }
    Ok(Some(FontPatch {
        family: family.to_string(),
        font_file: file,
        weight: weight as u16,
    }))
}

pub fn validate_ttf_bytes(bytes: &[u8], file: &str) -> Result<(), String> {
    let invalid =
        |detail: &str| format!("PC patch TTF is missing or invalid: {file} ({detail})");
    if bytes.len() < MIN_FONT_BYTES || bytes.len() > MAX_FONT_BYTES {
        return Err(invalid("size out of range"));
    }
    if bytes[0..4] != [0, 1, 0, 0] {
        return Err(invalid("unsupported sfnt magic"));
    }
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    if num_tables == 0 {
        return Err(invalid("missing table directory"));
    }
    let directory_end = num_tables
        .checked_mul(16)
        .and_then(|size| size.checked_add(12))
        .ok_or_else(|| invalid("table directory overflow"))?;
    if directory_end > bytes.len() {
        return Err(invalid("truncated table directory"));
    }
    for index in 0..num_tables {
        let record = 12 + index * 16;
        let offset = u32::from_be_bytes([
            bytes[record + 8],
            bytes[record + 9],
            bytes[record + 10],
            bytes[record + 11],
        ]) as usize;
        let length = u32::from_be_bytes([
            bytes[record + 12],
            bytes[record + 13],
            bytes[record + 14],
            bytes[record + 15],
        ]) as usize;
        let end = offset
            .checked_add(length)
            .ok_or_else(|| invalid("table range overflow"))?;
        if end > bytes.len() {
            return Err(invalid("table out of bounds"));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod test_support {
    /// Minimal sfnt with head/hhea/maxp/cmap(format 0)/hmtx tables. Each ASCII
    /// codepoint in `codepoints` maps to a distinct glyph id.
    pub(crate) fn minimal_ttf(codepoints: &[char]) -> Vec<u8> {
        let glyph_count = codepoints.len() as u16 + 1;
        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[40..42].copy_from_slice(&1000i16.to_be_bytes());
        head[50..52].copy_from_slice(&0u16.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&glyph_count.to_be_bytes());
        let mut maxp = vec![0u8; 6];
        maxp[0..4].copy_from_slice(&0x0000_5000u32.to_be_bytes());
        maxp[4..6].copy_from_slice(&glyph_count.to_be_bytes());
        let mut hmtx = Vec::with_capacity(glyph_count as usize * 4);
        for _ in 0..glyph_count {
            hmtx.extend_from_slice(&500u16.to_be_bytes());
            hmtx.extend_from_slice(&0i16.to_be_bytes());
        }
        let mut cmap = Vec::with_capacity(12 + 262);
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&12u32.to_be_bytes());
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&262u16.to_be_bytes());
        cmap.extend_from_slice(&0u16.to_be_bytes());
        let mut glyphs = [0u8; 256];
        for (index, ch) in codepoints.iter().enumerate() {
            let cp = *ch as u32;
            if cp < 256 {
                glyphs[cp as usize] = index as u8 + 1;
            }
        }
        cmap.extend_from_slice(&glyphs);
        let tables: [(&[u8; 4], Vec<u8>); 5] = [
            (b"cmap", cmap),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"maxp", maxp),
        ];
        let mut font = Vec::new();
        font.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        font.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        font.extend_from_slice(&0u16.to_be_bytes());
        font.extend_from_slice(&0u16.to_be_bytes());
        font.extend_from_slice(&0u16.to_be_bytes());
        let directory_size = 12 + tables.len() * 16;
        let mut offset = directory_size;
        let mut records = Vec::new();
        let mut body = Vec::new();
        for (tag, data) in &tables {
            records.extend_from_slice(*tag);
            records.extend_from_slice(&0u32.to_be_bytes());
            records.extend_from_slice(&(offset as u32).to_be_bytes());
            records.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(data);
            offset += data.len();
        }
        font.extend_from_slice(&records);
        font.extend_from_slice(&body);
        font
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::minimal_ttf;
    use super::*;

    fn hook_text() -> String {
        [
            "[global]",
            "LoadDll=FONTCHANGER.dll",
            "[Font]",
            "Charset=128",
            "A=1",
            "IA=1",
            "W=1",
            "IW=0",
            "HeightScaleFactor=100",
            "WidthScaleFactor=100",
            "FontName=\"Test Font\"",
            "FontFileName=\"fonts\\My Font.ttf\"",
            "Weight=600",
        ]
        .join("\r\n")
    }

    fn parse_text(text: &str) -> Result<Option<FontPatch>, String> {
        parse_hook(text.as_bytes())
    }

    #[test]
    fn parses_common_fontchanger_profile() {
        let patch = parse_text(&hook_text()).unwrap().unwrap();
        assert_eq!(patch.family, "Test Font");
        assert_eq!(patch.font_file, "fonts/My Font.ttf");
        assert_eq!(patch.weight, 600);
        assert!(patch.bold());
        let comment = format!("# comment\n; another\n\n{}", hook_text());
        assert_eq!(parse_text(&comment).unwrap().unwrap(), patch);
    }

    #[test]
    fn decodes_hook_encodings_strictly() {
        let text = hook_text().replace("Test Font", "テストフォント");
        let expected = parse_hook(text.as_bytes()).unwrap().unwrap();
        assert_eq!(expected.family, "テストフォント");
        let utf8 = text.as_bytes();
        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice(utf8);
        assert_eq!(parse_hook(&with_bom).unwrap().unwrap(), expected);
        let mut utf16le = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(parse_hook(&utf16le).unwrap().unwrap(), expected);
        let mut utf16be = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            utf16be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(parse_hook(&utf16be).unwrap().unwrap(), expected);
        let sjis_text = hook_text();
        let (sjis, _, had_errors) = SHIFT_JIS.encode(&sjis_text);
        assert!(!had_errors);
        assert_eq!(parse_hook(&sjis).unwrap().unwrap(), parse_text(&sjis_text).unwrap().unwrap());
        let gbk_text = hook_text().replace("Test Font", "测试字体");
        let (gbk, _, had_errors) = GBK.encode(&gbk_text);
        assert!(!had_errors);
        assert_eq!(parse_hook(&gbk).unwrap().unwrap().family, "测试字体");
        assert!(parse_hook(&[0xFF, 0xFF, 0xFF]).is_err());
        assert!(parse_hook(&[0xFF, 0xFE, 0x41]).is_err());
        assert!(parse_hook(&[0xFE, 0xFF, 0xD8, 0x00]).is_err());
    }

    #[test]
    fn non_fontchanger_hooks_return_none() {
        assert_eq!(parse_text("").unwrap(), None);
        assert_eq!(parse_text("[global]\nLoadDll=Other.dll\n").unwrap(), None);
        assert_eq!(parse_text("key=value\n").unwrap(), None);
        assert_eq!(
            parse_text("[global]\nLoadDll=FONTCHANGER.dll\nA=1\nA=2\n"),
            Err("Duplicate PC font patch setting".to_string())
        );
        assert_eq!(
            parse_text("[global]\nLoadDll=Other.dll\nA=1\nA=2\n").unwrap(),
            None
        );
    }

    #[test]
    fn rejects_duplicate_and_unsupported_settings() {
        let base = hook_text();
        assert!(parse_text(&format!("{base}\n[global]\nLoadDll=FONTCHANGER.dll"))
            .unwrap_err()
            .contains("Duplicate"));
        for (key, value) in [
            ("Charset", "932"),
            ("A", "2"),
            ("IA", "0"),
            ("W", "0"),
            ("IW", "1"),
            ("HeightScaleFactor", "101"),
            ("WidthScaleFactor", "99"),
            ("Charset", "abc"),
            ("Weight", "99"),
            ("Weight", "901"),
            ("Weight", "1000"),
            ("FontName", ""),
        ] {
            let text = strip_setting(&base, key);
            let text = format!("{text}\n[Font]\n{key}={value}");
            let result = parse_text(&text);
            assert!(result.is_err(), "{key}={value} should be rejected");
        }
        let too_long = "x".repeat(129);
        let text = strip_setting(&base, "FontName");
        assert!(
            parse_text(&format!("{text}\n[Font]\nFontName={too_long}")).is_err()
        );
        let missing_weight = strip_setting(&base, "Weight");
        assert!(
            parse_text(&missing_weight).unwrap_err().contains("missing weight")
        );
    }

    fn strip_setting(base: &str, key: &str) -> String {
        base.split("\r\n")
            .filter(|line| {
                !line
                    .split_once('=')
                    .is_some_and(|(name, _)| name.eq_ignore_ascii_case(key))
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    #[test]
    fn rejects_invalid_font_paths() {
        let base = hook_text();
        for bad in [
            "..\\evil.ttf",
            "fonts/../evil.ttf",
            "/abs/font.ttf",
            "C:\\fonts\\font.ttf",
            "font.otf",
            "fonts//font.ttf",
            "fonts/./font.ttf",
            "fonts/",
            "fonts/font.ttf\u{0001}",
            &format!("{}.ttf", "a".repeat(241)),
        ] {
            let text = replace_value(&base, "FontFileName", bad);
            let error = parse_text(&text).unwrap_err();
            assert!(
                error.contains("PC patch font") || error.contains("PC font patch"),
                "unexpected error for {bad:?}: {error}"
            );
        }
        let nested = replace_value(&base, "FontFileName", "data\\fonts\\ok.TTF");
        assert_eq!(
            parse_text(&nested).unwrap().unwrap().font_file,
            "data/fonts/ok.TTF"
        );
    }

    fn replace_value(base: &str, key: &str, value: &str) -> String {
        base.split("\r\n")
            .map(|line| {
                match line.split_once('=') {
                    Some((name, _)) if name.eq_ignore_ascii_case(key) => {
                        format!("{name}={value}")
                    }
                    _ => line.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    #[test]
    fn rejects_oversized_hook() {
        let mut bytes = hook_text().into_bytes();
        bytes.resize(MAX_HOOK_BYTES + 1, b' ');
        assert!(parse_hook(&bytes).unwrap_err().contains("64 KiB"));
    }

    #[test]
    fn validates_ttf_magic_size_and_directory() {
        let ttf = minimal_ttf(&['A', 'B']);
        assert!(validate_ttf_bytes(&ttf, "font.ttf").is_ok());
        assert!(validate_ttf_bytes(&[0u8; 11], "font.ttf").is_err());
        let mut wrong_magic = ttf.clone();
        wrong_magic[0..4].copy_from_slice(&0x7472_7565u32.to_be_bytes());
        assert!(validate_ttf_bytes(&wrong_magic, "font.ttf").unwrap_err().contains("invalid"));
        let mut truncated = ttf.clone();
        truncated.truncate(20);
        assert!(validate_ttf_bytes(&truncated, "font.ttf").is_err());
        let mut out_of_bounds = ttf.clone();
        out_of_bounds[12 + 8..12 + 12].copy_from_slice(&(ttf.len() as u32).to_be_bytes());
        assert!(validate_ttf_bytes(&out_of_bounds, "font.ttf").is_err());
        let mut zero_tables = ttf.clone();
        zero_tables[4..6].copy_from_slice(&0u16.to_be_bytes());
        assert!(validate_ttf_bytes(&zero_tables, "font.ttf").is_err());
        let oversized = vec![0u8; MAX_FONT_BYTES + 1];
        assert!(validate_ttf_bytes(&oversized, "font.ttf").is_err());
    }

    #[test]
    fn weight_bold_mapping_matches_typography() {
        for weight in [100, 300, 400, 500, 599] {
            assert!(!weight_is_bold(weight), "weight {weight}");
        }
        for weight in [600, 700, 900] {
            assert!(weight_is_bold(weight), "weight {weight}");
        }
        assert_eq!(resolve_weight(400, false), 400);
        assert_eq!(resolve_weight(400, true), 700);
        assert_eq!(resolve_weight(800, true), 800);
        assert!(!style_is_bold(400, false));
        assert!(style_is_bold(400, true));
        assert!(style_is_bold(600, false));
        assert!(style_is_bold(300, true));
    }
}
