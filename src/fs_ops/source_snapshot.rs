//! Remove only a verified transferred source tree, never newly arrived entries.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
#[derive(PartialEq, Eq)]
struct Version {
    directory: bool,
    size: u64,
    modified: Option<SystemTime>,
}
pub(crate) struct SourceSnapshot {
    root: PathBuf,
    entries: BTreeMap<PathBuf, Version>,
}
impl SourceSnapshot {
    pub(crate) fn capture(root: &Path) -> Result<Self, String> {
        let mut entries = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(path) = pending.pop() {
            let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink() {
                return Err("source contains a link; move not attempted".into());
            }
            if meta.is_dir() {
                for item in fs::read_dir(&path).map_err(|e| e.to_string())? {
                    pending.push(item.map_err(|e| e.to_string())?.path());
                }
            }
            entries.insert(
                path,
                Version {
                    directory: meta.is_dir(),
                    size: if meta.is_dir() { 0 } else { meta.len() },
                    modified: meta.modified().ok(),
                },
            );
        }
        Ok(Self {
            root: root.to_path_buf(),
            entries,
        })
    }
    pub(crate) fn remove(self) -> Result<(), String> {
        if Self::capture(&self.root)?.entries != self.entries {
            return Err("copy completed, source changed during transfer; source retained".into());
        }
        for (path, version) in self.entries.iter().rev() {
            let result = if version.directory {
                fs::remove_dir(path)
            } else {
                fs::remove_file(path)
            };
            result.map_err(|e| {
                format!(
                    "copy completed, source removal failed ({}): {e}",
                    path.display()
                )
            })?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_or_added_sources_are_never_removed() {
        for add in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join("source");
            fs::create_dir(&source).unwrap();
            fs::write(source.join("old"), "old").unwrap();
            let snapshot = SourceSnapshot::capture(&source).unwrap();
            fs::write(source.join(if add { "new" } else { "old" }), "new contents").unwrap();
            assert!(snapshot.remove().is_err());
            assert!(source.join("old").exists());
        }
    }
    #[test]
    fn verified_empty_and_nested_folders_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        fs::create_dir_all(source.join("nested/empty")).unwrap();
        fs::write(source.join("nested/file"), "content").unwrap();
        SourceSnapshot::capture(&source).unwrap().remove().unwrap();
        assert!(!source.exists());
    }
}
