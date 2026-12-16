use crate::launch_settings::GameLanguage;
use engine::PatchBundle;
use std::fs;
use std::path::{Path, PathBuf};

/// 根目录直接子目录（排序保证确定性）中第一个包含 `patch.toml` 的目录。
pub fn find_patch_dir(root: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && path.join("patch.toml").is_file())
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

macro_rules! warn {
    ($($arg:tt)*) => {{
        #[cfg(target_os = "android")]
        log::warn!($($arg)*);
        #[cfg(not(target_os = "android"))]
        std::eprintln!($($arg)*);
    }};
}

pub enum Source<T> {
    Original,
    Patch(PatchBundle),
    Installed(T),
}

pub fn select(
    root: &Path,
    language: GameLanguage,
) -> Result<Source<engine::overlay::Overlay>, String> {
    choose(root, language, || {
        let mut candidates = Vec::new();
        for entry in fs::read_dir(root).ok()?.flatten() {
            if entry.file_type().is_ok_and(|ty| ty.is_file()) {
                if let Ok(name) = entry.file_name().into_string() {
                    if name.to_ascii_lowercase().ends_with(".exe") {
                        candidates.push(name);
                    }
                }
            }
        }
        candidates.sort();
        for name in candidates {
            let result = fs::File::open(root.join(&name))
                .map_err(|e| e.to_string())
                .and_then(engine::installed::detect)
                .and_then(engine::overlay::Overlay::new);
            match result {
                Ok(overlay) => return Some(overlay),
                Err(e) => warn!("[PATCH] 跳过 {name}: {e}"),
            }
        }
        None
    })
}

fn choose<T>(
    root: &Path,
    language: GameLanguage,
    installed: impl FnOnce() -> Option<T>,
) -> Result<Source<T>, String> {
    if language == GameLanguage::Ja {
        return Ok(Source::Original);
    }
    if let Some(dir) = find_patch_dir(root) {
        match PatchBundle::load(&dir) {
            Ok(patch) => return Ok(Source::Patch(patch)),
            Err(e) => warn!("[PATCH] 无法加载 {}: {e}", dir.display()),
        }
    }
    if let Some(overlay) = installed() {
        return Ok(Source::Installed(overlay));
    }
    if language == GameLanguage::ZhCn {
        return Err(
            "没有可用的中文补丁。请检查游戏目录中的现成汉化文件或含 patch.toml 的补丁目录。".into(),
        );
    }
    warn!("[PATCH] 未发现可用汉化，使用原版");
    Ok(Source::Original)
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
                "remajiro-android-patch-{tag}-{}-{}",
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

    fn write_patch(dir: &Path, manifest: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("patch.toml"), manifest).unwrap();
    }

    #[test]
    fn language_matrix_and_precedence() {
        use GameLanguage::*;
        let root = TempDir::new("languages");
        let path = root.path();
        for damaged in [false, true] {
            if damaged {
                fs::write(path.join("damaged.exe"), b"MZ").unwrap();
                write_patch(&path.join("patch"), "format = 2");
            }
            assert!(matches!(select(path, Ja), Ok(Source::Original)));
            assert!(matches!(select(path, Auto), Ok(Source::Original)));
            let error = select(path, ZhCn).err().unwrap();
            assert!(error.contains("现成汉化") && error.contains("patch.toml"));
            assert!(matches!(choose(path, Ja, || Some(1)), Ok(Source::Original)));
            for language in [Auto, ZhCn] {
                assert!(matches!(
                    choose(path, language, || Some(1)),
                    Ok(Source::Installed(1))
                ));
            }
        }
        write_patch(&path.join("patch"), "format = 1\nid = \"zh\"\n");
        for language in [Auto, ZhCn] {
            assert!(matches!(
                choose::<()>(path, language, || panic!()),
                Ok(Source::Patch(_))
            ));
        }
        assert!(matches!(select(path, Ja), Ok(Source::Original)));
    }

    #[test]
    fn find_patch_dir_prefers_sorted_direct_child_with_manifest_file() {
        let root = TempDir::new("sorted");
        write_patch(&root.path().join("b_patch"), "format = 1\nid = \"b\"\n");
        write_patch(&root.path().join("a_patch"), "format = 1\nid = \"a\"\n");
        write_patch(
            &root.path().join("nested").join("inner"),
            "format = 1\nid = \"inner\"\n",
        );
        fs::create_dir_all(root.path().join("fake").join("patch.toml")).unwrap();
        assert_eq!(
            find_patch_dir(root.path()),
            Some(root.path().join("a_patch"))
        );

        let empty = TempDir::new("empty");
        assert_eq!(find_patch_dir(empty.path()), None);
    }
}
