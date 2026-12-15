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

/// 按宿主语言选择补丁：Ja 始终用原版数据；Auto 优先补丁、失败回退原版；
/// ZhCn 必须找到并成功加载中文补丁。
pub fn select_patch(
    root: &Path,
    language: GameLanguage,
) -> Result<Option<PatchBundle>, String> {
    match language {
        GameLanguage::Ja => Ok(None),
        GameLanguage::Auto => {
            let Some(dir) = find_patch_dir(root) else {
                return Ok(None);
            };
            match PatchBundle::load(&dir) {
                Ok(bundle) => Ok(Some(bundle)),
                Err(error) => {
                    eprintln!(
                        "[PATCH] failed to load {}: {error}; falling back to original data",
                        dir.display()
                    );
                    Ok(None)
                }
            }
        }
        GameLanguage::ZhCn => {
            let dir = find_patch_dir(root).ok_or_else(|| {
                "缺少可用的中文补丁目录（patch.toml）".to_string()
            })?;
            PatchBundle::load(&dir)
                .map(Some)
                .map_err(|error| {
                    format!("缺少可用的中文补丁目录（patch.toml）：{error}")
                })
        }
    }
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
    fn without_patch_dir_only_ja_and_auto_succeed_with_no_patch() {
        let root = TempDir::new("none");
        assert!(select_patch(root.path(), GameLanguage::Ja).unwrap().is_none());
        assert!(select_patch(root.path(), GameLanguage::Auto).unwrap().is_none());
        let error = select_patch(root.path(), GameLanguage::ZhCn)
            .err()
            .expect("zh-CN without patch must fail");
        assert!(error.contains("缺少可用的中文补丁目录（patch.toml）"), "{error}");
    }

    #[test]
    fn valid_patch_dir_is_selected_for_auto_and_zh_cn_but_not_ja() {
        let root = TempDir::new("valid");
        write_patch(&root.path().join("patch"), "format = 1\nid = \"zh\"\n");
        assert!(select_patch(root.path(), GameLanguage::Ja).unwrap().is_none());
        let auto = select_patch(root.path(), GameLanguage::Auto)
            .unwrap()
            .expect("auto loads available patch");
        assert_eq!(auto.id(), "zh");
        assert_eq!(auto.locale(), None);
        assert_eq!(auto.ir_script_count(), 0);
        let zh = select_patch(root.path(), GameLanguage::ZhCn)
            .unwrap()
            .expect("zh-CN requires patch");
        assert_eq!(zh.id(), "zh");
    }

    #[test]
    fn broken_patch_falls_back_for_auto_and_fails_for_zh_cn() {
        let root = TempDir::new("broken");
        write_patch(&root.path().join("patch"), "format = 2\n");
        assert!(select_patch(root.path(), GameLanguage::Auto).unwrap().is_none());
        let error = select_patch(root.path(), GameLanguage::ZhCn)
            .err()
            .expect("zh-CN with broken patch must fail");
        assert!(error.contains("缺少可用的中文补丁目录（patch.toml）"), "{error}");
        assert!(select_patch(root.path(), GameLanguage::Ja).unwrap().is_none());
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
        assert_eq!(find_patch_dir(root.path()), Some(root.path().join("a_patch")));

        let empty = TempDir::new("empty");
        assert_eq!(find_patch_dir(empty.path()), None);
    }
}
