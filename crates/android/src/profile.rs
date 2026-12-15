use engine::profile::GameProfile;
use formats::archive::ArcIndex;
use formats::save::SavLayout;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const PRIORITY_VOLUMES: [&str; 7] = [
    "update", "fastdata", "scenario", "data", "slowdata", "stream", "voice",
];

/// 解析作品档案：显式名 → 存档魔数 → `.env` 分辨率（松散文件/ARC 成员）→ 保守默认。
///
/// 任何一步失败都只记日志并继续下一优先级；最终无法判定时回退 `OWARUSEKAI` 并 warn。
pub fn resolve_game_profile(
    profile: &str,
    root: &Path,
    save_dir: &Path,
) -> &'static GameProfile {
    let supplied = profile.trim();
    if let Some(resolved) = explicit_profile(supplied) {
        eprintln!(
            "[PROFILE] explicit profile {supplied:?} -> {}", resolved.bin_name
        );
        return resolved;
    }
    if !supplied.is_empty() && !supplied.eq_ignore_ascii_case("auto") {
        eprintln!("[PROFILE] unknown profile {supplied:?}; auto-detecting");
    }
    if let Some(resolved) = profile_from_saves(save_dir) {
        return resolved;
    }
    match detect_client_dimensions(root) {
        Some(dimensions) => {
            if let Some(resolved) = profile_from_dimensions(dimensions, root) {
                return resolved;
            }
            eprintln!(
                "[PROFILE] ambiguous: resolution {}x{} has no known profile mapping; defaulting to {}",
                dimensions.0, dimensions.1, GameProfile::OWARUSEKAI.bin_name
            );
        }
        None => {
            eprintln!(
                "[PROFILE] ambiguous: no explicit profile, save magic, or .env resolution; defaulting to {}",
                GameProfile::OWARUSEKAI.bin_name
            );
        }
    }
    &GameProfile::OWARUSEKAI
}

fn explicit_profile(profile: &str) -> Option<&'static GameProfile> {
    match profile.to_ascii_lowercase().as_str() {
        "owarusekai" | "owaru" | "ostb" => Some(&GameProfile::OWARUSEKAI),
        "ruri" => Some(&GameProfile::RURI),
        "paradise" | "fd" => Some(&GameProfile::PARADISE),
        _ => None,
    }
}

fn profile_from_saves(save_dir: &Path) -> Option<&'static GameProfile> {
    let mut candidates: Vec<(String, PathBuf)> = top_level_files(save_dir)
        .into_iter()
        .filter(|(name, _)| {
            let lower = name.to_lowercase();
            lower.starts_with("majiro_") && lower.ends_with(".sav")
        })
        .collect();
    candidates.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (name, path) in candidates {
        let Ok(mut file) = fs::File::open(&path) else {
            continue;
        };
        let mut magic = [0u8; 16];
        if file.read_exact(&mut magic).is_err() {
            continue;
        }
        let Some(layout) = SavLayout::detect(&magic) else {
            continue;
        };
        let resolved = if layout == SavLayout::RURI {
            &GameProfile::RURI
        } else if layout == SavLayout::FD {
            &GameProfile::PARADISE
        } else {
            if layout == SavLayout::V102 {
                eprintln!(
                    "[PROFILE] legacy save layout MajiroSavV1.102 in {name}; using {}",
                    GameProfile::OWARUSEKAI.bin_name
                );
            }
            &GameProfile::OWARUSEKAI
        };
        eprintln!(
            "[PROFILE] save {name} magic {} -> {}",
            std::str::from_utf8(&layout.magic[..]).unwrap_or("?"),
            resolved.bin_name
        );
        return Some(resolved);
    }
    None
}

fn profile_from_dimensions(
    (width, height): (u32, u32),
    root: &Path,
) -> Option<&'static GameProfile> {
    match (width, height) {
        (1280, 720) => {
            eprintln!("[PROFILE] .env resolution 1280x720 -> ruri");
            Some(&GameProfile::RURI)
        }
        (1024, 576) => {
            if has_priority_volume(root) {
                eprintln!(
                    "[PROFILE] .env resolution 1024x576 with priority volume arc -> paradise"
                );
                Some(&GameProfile::PARADISE)
            } else {
                eprintln!(
                    "[PROFILE] .env resolution 1024x576 without priority volume arc -> owrusekai"
                );
                Some(&GameProfile::OWARUSEKAI)
            }
        }
        _ => None,
    }
}

fn detect_client_dimensions(root: &Path) -> Option<(u32, u32)> {
    let mut loose: Vec<(String, PathBuf)> = top_level_files(root)
        .into_iter()
        .filter(|(name, _)| {
            let lower = name.to_lowercase();
            lower == ".env" || lower.ends_with(".env")
        })
        .collect();
    loose.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (name, path) in loose {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if let Some(dimensions) = parse_env_dimensions(&text) {
            eprintln!("[PROFILE] read resolution from loose {name}");
            return Some(dimensions);
        }
    }
    arc_env_dimensions(root)
}

fn arc_env_dimensions(root: &Path) -> Option<(u32, u32)> {
    let mut arcs: Vec<(String, PathBuf)> = top_level_files(root)
        .into_iter()
        .filter(|(name, _)| name.to_lowercase().ends_with(".arc"))
        .collect();
    arcs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (name, path) in arcs {
        let Ok(index) = ArcIndex::open(&path) else {
            continue;
        };
        let mut env_names: Vec<String> = index
            .entry_names()
            .filter(|entry| entry.to_lowercase().ends_with(".env"))
            .map(str::to_owned)
            .collect();
        env_names.sort();
        for entry in env_names {
            let Some(bytes) = index.find(&entry) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            if let Some(dimensions) = parse_env_dimensions(&text) {
                eprintln!("[PROFILE] read resolution from {entry} in {name}");
                return Some(dimensions);
            }
        }
    }
    None
}

fn top_level_files(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        files.push((name, entry.path()));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

fn has_priority_volume(root: &Path) -> bool {
    top_level_files(root)
        .into_iter()
        .any(|(name, _)| is_priority_volume_name(&name))
}

fn is_priority_volume_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let Some(stem) = lower.strip_suffix(".arc") else {
        return false;
    };
    PRIORITY_VOLUMES.iter().any(|base| {
        let Some(suffix) = stem.strip_prefix(base) else {
            return false;
        };
        suffix.is_empty()
            || (suffix.bytes().all(|byte| byte.is_ascii_digit())
                && suffix
                    .parse::<u32>()
                    .is_ok_and(|number| (1..=12).contains(&number)))
    })
}

/// 解析 `.env` 中的 `CLIENT_WIDTH` / `CLIENT_HEIGHT`（行格式 `KEY value`，`//` 起为注释）。
pub fn parse_env_dimensions(text: &str) -> Option<(u32, u32)> {
    let text = text.trim_start_matches('\u{feff}');
    let mut width = None;
    let mut height = None;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or("");
        let mut tokens = line.split_whitespace();
        let (Some(key), Some(value)) = (tokens.next(), tokens.next()) else {
            continue;
        };
        match key {
            "CLIENT_WIDTH" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    width = Some(parsed);
                }
            }
            "CLIENT_HEIGHT" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    height = Some(parsed);
                }
            }
            _ => {}
        }
    }
    match (width, height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => Some((width, height)),
        _ => None,
    }
}

/// 与 Java 侧 `MajiroProfile` 相同的自动推导指纹：`mjo-` + SHA-256 前 6 字节小写 hex。
///
/// 顶层 `.arc` 按小写文件名升序（稳定）拼接 `name_lower\0{size}\n`；没有 `.arc` 时改用
/// 顶层 `start.mjo`（大小写不敏感）拼接 `start.mjo\0{size}\n`；两者都无返回 `None`。
pub fn derive_profile(root: &Path) -> Option<String> {
    let files = top_level_files(root);
    let mut arcs: Vec<(String, u64)> = Vec::new();
    for (name, path) in &files {
        let lower = name.to_lowercase();
        if lower.ends_with(".arc") {
            let Ok(metadata) = fs::metadata(path) else {
                continue;
            };
            arcs.push((lower, metadata.len()));
        }
    }
    arcs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut fingerprint = Vec::new();
    if !arcs.is_empty() {
        for (name, size) in arcs {
            fingerprint.extend_from_slice(name.as_bytes());
            fingerprint.push(0);
            fingerprint.extend_from_slice(size.to_string().as_bytes());
            fingerprint.push(b'\n');
        }
    } else {
        let mut starts: Vec<(String, u64)> = Vec::new();
        for (name, path) in &files {
            let lower = name.to_lowercase();
            if lower == "start.mjo" {
                let Ok(metadata) = fs::metadata(path) else {
                    continue;
                };
                starts.push((lower, metadata.len()));
            }
        }
        starts.sort_by(|a, b| a.0.cmp(&b.0));
        let (_, size) = starts.first()?;
        fingerprint.extend_from_slice(b"start.mjo");
        fingerprint.push(0);
        fingerprint.extend_from_slice(size.to_string().as_bytes());
        fingerprint.push(b'\n');
    }
    let digest = sha256(&fingerprint);
    let mut profile = String::from("mjo-");
    for byte in &digest[..6] {
        use std::fmt::Write;
        let _ = write!(&mut profile, "{byte:02x}");
    }
    Some(profile)
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
        0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
        0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
        0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut schedule = [0u32; 64];
        for (index, word) in chunk.chunks_exact(4).enumerate() {
            schedule[index] =
                u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(schedule[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
    let mut digest = [0u8; 32];
    for (index, word) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "remajiro-android-profile-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn arc_fixture(members: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut names = Vec::new();
        for (name, _) in members {
            names.extend_from_slice(name);
            names.push(0);
        }
        let names_off = 0x1C + members.len() * 12;
        let data_off = names_off + names.len();
        let mut table = Vec::new();
        let mut cursor = data_off;
        for (name, payload) in members {
            let hash = formats::crypto::crc32(name);
            table.extend_from_slice(&hash.to_le_bytes());
            table.extend_from_slice(&(cursor as u32).to_le_bytes());
            table.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cursor += payload.len();
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"MajiroArcV2.000\0");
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

    fn save_magic(layout: &SavLayout) -> Vec<u8> {
        let mut bytes = vec![0u8; 16];
        bytes[..15].copy_from_slice(&layout.magic[..]);
        bytes
    }

    #[test]
    fn explicit_names_and_aliases_are_case_insensitive() {
        let nowhere = Path::new("/nonexistent/remajiro-profile-root");
        for name in ["owarusekai", "OWARU", "ostb", " OStb "] {
            assert_eq!(
                resolve_game_profile(name, nowhere, nowhere),
                &GameProfile::OWARUSEKAI,
                "{name}"
            );
        }
        assert_eq!(
            resolve_game_profile("Ruri", nowhere, nowhere),
            &GameProfile::RURI
        );
        for name in ["paradise", "FD", "Paradise"] {
            assert_eq!(
                resolve_game_profile(name, nowhere, nowhere),
                &GameProfile::PARADISE,
                "{name}"
            );
        }
    }

    #[test]
    fn save_magic_selects_profile_before_env() {
        for (layout, expected) in [
            (SavLayout::RURI, &GameProfile::RURI),
            (SavLayout::FD, &GameProfile::PARADISE),
            (SavLayout::OWARUSEKAI, &GameProfile::OWARUSEKAI),
            (SavLayout::V102, &GameProfile::OWARUSEKAI),
        ] {
            let root = TempDir::new("save-root");
            let save_dir = TempDir::new("save-dir");
            fs::write(
                root.path().join(".env"),
                "CLIENT_WIDTH 1024\nCLIENT_HEIGHT 576\n",
            )
            .unwrap();
            fs::write(save_dir.path().join("majiro_000.sav"), save_magic(&layout))
                .unwrap();
            assert_eq!(
                resolve_game_profile("auto", root.path(), save_dir.path()),
                expected,
                "{:?}",
                layout.magic
            );
        }
    }

    #[test]
    fn unreadable_or_unknown_saves_are_skipped() {
        let root = TempDir::new("save-skip-root");
        let save_dir = TempDir::new("save-skip-dir");
        fs::write(save_dir.path().join("majiro_bad.sav"), b"short").unwrap();
        fs::write(save_dir.path().join("majiro_unknown.sav"), vec![0u8; 16]).unwrap();
        fs::write(
            save_dir.path().join("majiro_good.sav"),
            save_magic(&SavLayout::FD),
        )
        .unwrap();
        fs::write(save_dir.path().join("other.sav"), save_magic(&SavLayout::RURI))
            .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), save_dir.path()),
            &GameProfile::PARADISE
        );
    }

    #[test]
    fn loose_env_resolution_maps_profiles() {
        let root = TempDir::new("loose-ruri");
        fs::write(
            root.path().join(".ENV"),
            "// comment\nCLIENT_WIDTH 1280\nCLIENT_HEIGHT 720 // trailing\n",
        )
        .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::RURI
        );

        let root = TempDir::new("loose-owarusekai");
        fs::write(
            root.path().join("game.env"),
            "CLIENT_WIDTH 1024\nCLIENT_HEIGHT 576\n",
        )
        .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::OWARUSEKAI
        );

        let root = TempDir::new("loose-paradise");
        fs::write(
            root.path().join(".env"),
            "CLIENT_WIDTH 1024\nCLIENT_HEIGHT 576\n",
        )
        .unwrap();
        fs::write(root.path().join("data.arc"), b"not a real archive").unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::PARADISE
        );
    }

    #[test]
    fn arc_env_member_resolution_and_priority_volume() {
        let root = TempDir::new("arc-ruri");
        fs::write(
            root.path().join("main.arc"),
            arc_fixture(&[
                (b"other.txt", b"x"),
                (
                    b"sub/Client.ENV",
                    b"CLIENT_WIDTH 1280\nCLIENT_HEIGHT 720\n",
                ),
            ]),
        )
        .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::RURI
        );

        let root = TempDir::new("arc-owarusekai");
        fs::write(
            root.path().join("main.arc"),
            arc_fixture(&[(
                b"sys/.env",
                b"CLIENT_WIDTH 1024\nCLIENT_HEIGHT 576\n",
            )]),
        )
        .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::OWARUSEKAI
        );

        let root = TempDir::new("arc-paradise");
        fs::write(
            root.path().join("voice.arc"),
            arc_fixture(&[(
                b".env",
                b"CLIENT_WIDTH 1024\nCLIENT_HEIGHT 576\n",
            )]),
        )
        .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::PARADISE
        );
    }

    #[test]
    fn unknown_or_missing_resolution_defaults_to_owarusekai() {
        let root = TempDir::new("unknown-resolution");
        fs::write(
            root.path().join(".env"),
            "CLIENT_WIDTH 1920\nCLIENT_HEIGHT 1080\n",
        )
        .unwrap();
        assert_eq!(
            resolve_game_profile("auto", root.path(), root.path()),
            &GameProfile::OWARUSEKAI
        );

        let root = TempDir::new("no-signals");
        assert_eq!(
            resolve_game_profile("x", root.path(), root.path()),
            &GameProfile::OWARUSEKAI
        );
    }

    #[test]
    fn priority_volume_names_follow_suffix_range() {
        for name in [
            "update.arc",
            "FASTDATA.ARC",
            "scenario.arc",
            "data.arc",
            "slowdata.arc",
            "stream.arc",
            "voice.arc",
            "data1.arc",
            "data12.arc",
            "voice9.arc",
            "update01.arc",
        ] {
            assert!(is_priority_volume_name(name), "{name}");
        }
        for name in [
            "data0.arc",
            "data13.arc",
            "datax.arc",
            "database.arc",
            "stream.arc.bak",
            "data",
            ".arc",
            "misc.arc",
        ] {
            assert!(!is_priority_volume_name(name), "{name}");
        }
    }

    #[test]
    fn env_dimensions_parser_handles_comments_and_noise() {
        assert_eq!(
            parse_env_dimensions(
                "\u{feff}// header\r\nCLIENT_WIDTH 1280\r\nCLIENT_HEIGHT 720 // 16:9\r\n"
            ),
            Some((1280, 720))
        );
        assert_eq!(
            parse_env_dimensions("CLIENT_WIDTH\t1024\nCLIENT_HEIGHT\t576"),
            Some((1024, 576))
        );
        assert_eq!(parse_env_dimensions("CLIENT_WIDTH 1024\n"), None);
        assert_eq!(
            parse_env_dimensions("CLIENT_WIDTH abc\nCLIENT_HEIGHT 576\n"),
            None
        );
        assert_eq!(
            parse_env_dimensions("CLIENT_WIDTH 0\nCLIENT_HEIGHT 576\n"),
            None
        );
        assert_eq!(
            parse_env_dimensions(
                "CLIENT_WIDTH 1024\nCLIENT_HEIGHT 576\nCLIENT_WIDTH x\n"
            ),
            Some((1024, 576))
        );
        assert_eq!(parse_env_dimensions(""), None);
        assert_eq!(parse_env_dimensions("CLIENT_WIDTH=1024\nCLIENT_HEIGHT=576\n"), None);
    }

    #[test]
    fn sha256_matches_standard_vectors() {
        assert_eq!(
            sha256(b"abc"),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde,
                0x5d, 0xae, 0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c,
                0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
            ]
        );
        assert_eq!(
            sha256(b""),
            [
                0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8,
                0x99, 0x6f, 0xb9, 0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c,
                0xa4, 0x95, 0x99, 0x1b, 0x78, 0x52, 0xb8, 0x55,
            ]
        );
    }

    #[test]
    fn derive_profile_matches_expected_fingerprints() {
        let root = TempDir::new("derive-arcs");
        fs::write(root.path().join("alpha.arc"), [1, 2, 3]).unwrap();
        fs::write(root.path().join("Beta.ARC"), [1, 2, 3, 4, 5]).unwrap();
        fs::write(root.path().join("ignore.txt"), b"zz").unwrap();
        assert_eq!(
            derive_profile(root.path()).as_deref(),
            Some("mjo-af5a92930e06")
        );

        let root = TempDir::new("derive-start");
        fs::write(root.path().join("START.MJO"), b"1234567").unwrap();
        assert_eq!(
            derive_profile(root.path()).as_deref(),
            Some("mjo-8608122a5012")
        );

        let root = TempDir::new("derive-empty");
        assert_eq!(derive_profile(root.path()), None);
    }
}
