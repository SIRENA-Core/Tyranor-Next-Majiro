use crate::SystemTime;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
fn temp_sibling(target: &Path) -> PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "save".to_string());
    target.with_file_name(format!(".{name}.{}.{sequence}.tmp", std::process::id()))
}
fn atomic_write_file(target: &Path, data: &[u8]) -> Result<(), String> {
    let temp = temp_sibling(target);
    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(data)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        let renamed = std::fs::rename(&temp, target);
        #[cfg(windows)]
        let renamed = match renamed {
            Err(error)
                if target.exists()
                    && matches!(
                        error.kind(),
                        std::io::ErrorKind::AlreadyExists
                            | std::io::ErrorKind::PermissionDenied
                    ) =>
            {
                std::fs::remove_file(target)
                    .and_then(|()| std::fs::rename(&temp, target))
            }
            other => other,
        };
        renamed
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("write {}: {}", target.display(), error));
    }
    Ok(())
}
pub trait SaveStore: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, name: &str, data: &[u8]) -> Result<(), String>;
    fn delete(&self, name: &str);
    fn copy(&self, src: &str, dst: &str) -> Result<(), String>;
    fn last_modified(&self, name: &str) -> Option<SystemTime>;
}
pub struct FsStore {
    root: PathBuf,
}
impl FsStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
    /// 查找已存在文件：先精确匹配，再在目录顶层做 ASCII 大小写不敏感匹配（兼容 PC 大写文件名）。
    fn resolve_existing(&self, name: &str) -> Option<PathBuf> {
        let exact = self.path(name);
        if exact.is_file() {
            return Some(exact);
        }
        let entries = std::fs::read_dir(&self.root).ok()?;
        let mut matched: Option<(String, PathBuf)> = None;
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let lossy = file_name.to_string_lossy();
            if lossy.eq_ignore_ascii_case(name) {
                let path = entry.path();
                if path.is_file() {
                    let key = lossy.into_owned();
                    if matched.as_ref().is_none_or(|(prev, _)| key < *prev) {
                        matched = Some((key, path));
                    }
                }
            }
        }
        matched.map(|(_, path)| path)
    }
    fn ensure_root(&self) -> Result<(), String> {
        if let Err(error) = std::fs::create_dir_all(&self.root) {
            return Err(format!("create {}: {}", self.root.display(), error));
        }
        Ok(())
    }
}
impl SaveStore for FsStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let target = self.resolve_existing(name).unwrap_or_else(|| self.path(name));
        match std::fs::read(&target) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }
    fn write(&self, name: &str, data: &[u8]) -> Result<(), String> {
        self.ensure_root()?;
        let target = self.resolve_existing(name).unwrap_or_else(|| self.path(name));
        atomic_write_file(&target, data)
    }
    fn delete(&self, name: &str) {
        let target = self.resolve_existing(name).unwrap_or_else(|| self.path(name));
        if let Err(error) = std::fs::remove_file(&target) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[STORAGE] failed to delete {}: {}", name, error);
            }
        }
    }
    fn copy(&self, src: &str, dst: &str) -> Result<(), String> {
        let Some(data) = self.read(src)? else {
            return Err(format!("{src} does not exist"));
        };
        self.ensure_root()?;
        let target = self.resolve_existing(dst).unwrap_or_else(|| self.path(dst));
        atomic_write_file(&target, &data)
    }
    fn last_modified(&self, name: &str) -> Option<SystemTime> {
        let target = self.resolve_existing(name).unwrap_or_else(|| self.path(name));
        let modified = std::fs::metadata(&target)
            .and_then(|metadata| metadata.modified())
            .ok()?;
        Some(native_system_time(modified))
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn native_system_time(value: std::time::SystemTime) -> SystemTime {
    value
}
#[cfg(target_arch = "wasm32")]
fn native_system_time(value: std::time::SystemTime) -> SystemTime {
    SystemTime::UNIX_EPOCH
        + value.duration_since(std::time::UNIX_EPOCH).unwrap_or_default()
}
struct MemoryEntry {
    data: Vec<u8>,
    modified: SystemTime,
}
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<BTreeMap<String, MemoryEntry>>,
}
impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn names(&self) -> Vec<String> {
        self.entries.lock().unwrap().keys().cloned().collect()
    }
}
impl SaveStore for MemoryStore {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.entries.lock().unwrap().get(name).map(|entry| entry.data.clone()))
    }
    fn write(&self, name: &str, data: &[u8]) -> Result<(), String> {
        let modified = SystemTime::now();
        self.entries
            .lock()
            .unwrap()
            .insert(
                name.to_string(),
                MemoryEntry {
                    data: data.to_vec(),
                    modified,
                },
            );
        Ok(())
    }
    fn delete(&self, name: &str) {
        self.entries.lock().unwrap().remove(name);
    }
    fn copy(&self, src: &str, dst: &str) -> Result<(), String> {
        let mut entries = self.entries.lock().unwrap();
        let Some(source) = entries.get(src) else {
            return Err(format!("{src} does not exist"));
        };
        let entry = MemoryEntry {
            data: source.data.clone(),
            modified: source.modified,
        };
        entries.insert(dst.to_string(), entry);
        Ok(())
    }
    fn last_modified(&self, name: &str) -> Option<SystemTime> {
        self.entries.lock().unwrap().get(name).map(|entry| entry.modified)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    struct TempDir {
        path: PathBuf,
    }
    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "remajiro-storage-{tag}-{}-{sequence}-{nanos}",
                std::process::id()
            ));
            Self { path }
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
    fn dir_entries(path: &Path) -> Vec<String> {
        let mut names = std::fs::read_dir(path)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
    #[test]
    fn fs_store_repeated_writes_create_root_and_replace_atomically() {
        let temp = TempDir::new("replace");
        let root = temp.path.join("nested").join("saves");
        let store = FsStore::new(&root);
        assert_eq!(store.read("majiro_0000.sav").unwrap(), None);
        store.write("majiro_0000.sav", b"first").unwrap();
        assert_eq!(store.read("majiro_0000.sav").unwrap().as_deref(), Some(&b"first"[..]));
        store.write("majiro_0000.sav", b"second-longer-payload").unwrap();
        assert_eq!(
            store.read("majiro_0000.sav").unwrap().as_deref(),
            Some(&b"second-longer-payload"[..])
        );
        assert_eq!(
            std::fs::read(root.join("majiro_0000.sav")).unwrap(),
            b"second-longer-payload"
        );
        store.write("majiro_0001.sav", b"other").unwrap();
        assert_eq!(
            dir_entries(&root),
            vec!["majiro_0000.sav".to_string(), "majiro_0001.sav".to_string()]
        );
    }
    #[test]
    fn fs_store_copy_reads_then_replaces_destination() {
        let temp = TempDir::new("copy");
        let root = temp.path.join("saves");
        let store = FsStore::new(&root);
        store.write("src.sav", b"alpha").unwrap();
        store.copy("src.sav", "dst.sav").unwrap();
        assert_eq!(store.read("dst.sav").unwrap().as_deref(), Some(&b"alpha"[..]));
        store.write("src.sav", b"beta-updated").unwrap();
        store.copy("src.sav", "dst.sav").unwrap();
        assert_eq!(
            store.read("dst.sav").unwrap().as_deref(),
            Some(&b"beta-updated"[..])
        );
        assert_eq!(
            dir_entries(&root),
            vec!["dst.sav".to_string(), "src.sav".to_string()]
        );
        assert!(store.copy("missing.sav", "dst.sav").is_err());
        assert_eq!(
            store.read("dst.sav").unwrap().as_deref(),
            Some(&b"beta-updated"[..])
        );
    }
    #[test]
    fn fs_store_failed_rename_cleans_temp_file() {
        let temp = TempDir::new("failure");
        let root = temp.path.join("saves");
        std::fs::create_dir_all(root.join("blocked.sav")).unwrap();
        let store = FsStore::new(&root);
        let error = store.write("blocked.sav", b"payload").unwrap_err();
        assert!(error.contains("blocked.sav"), "{error}");
        assert!(root.join("blocked.sav").is_dir());
        assert_eq!(dir_entries(&root), vec!["blocked.sav".to_string()]);
    }
    #[cfg(unix)]
    #[test]
    fn fs_store_failed_temp_create_preserves_old_file() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new("readonly");
        let root = temp.path.join("saves");
        let store = FsStore::new(&root);
        store.write("slot.sav", b"old-content").unwrap();
        let original = std::fs::metadata(&root).unwrap().permissions();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o500)).unwrap();
        let result = store.write("slot.sav", b"new-content");
        let entries = dir_entries(&root);
        let preserved = store.read("slot.sav").unwrap();
        std::fs::set_permissions(&root, original).unwrap();
        if result.is_err() {
            assert_eq!(preserved.as_deref(), Some(&b"old-content"[..]));
            assert_eq!(entries, vec!["slot.sav".to_string()]);
        }
    }
    #[test]
    fn fs_store_case_insensitive_read_write_and_delete() {
        let temp = TempDir::new("case-insensitive");
        let root = temp.path.join("savedata");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("MAJIRO_0001.SAV"), b"pc-upper").unwrap();
        let store = FsStore::new(&root);
        assert_eq!(
            store.read("majiro_0001.sav").unwrap().as_deref(),
            Some(&b"pc-upper"[..])
        );
        assert!(store.last_modified("majiro_0001.sav").is_some());
        store.write("majiro_0001.sav", b"updated-pc").unwrap();
        assert_eq!(dir_entries(&root).len(), 1);
        assert_eq!(
            store.read("majiro_0001.sav").unwrap().as_deref(),
            Some(&b"updated-pc"[..])
        );
        store.delete("majiro_0001.sav");
        assert!(store.read("majiro_0001.sav").unwrap().is_none());
        assert!(dir_entries(&root).is_empty());
    }
}

