//! Verify the copied source before removing exactly the received entries.
use super::transfers::Transfers;
use super::*;
use std::collections::BTreeMap;
type SourceVersion = (bool, Option<u64>, Option<u32>);
#[derive(PartialEq, Eq)]
pub(crate) struct RemoteSourceSnapshot {
    root: String,
    entries: BTreeMap<String, SourceVersion>,
}
impl Transfers<'_> {
    pub(super) fn snapshot_source(&self, source: &str) -> Result<RemoteSourceSnapshot, String> {
        runtime().block_on(async {
            let mut entries = BTreeMap::new();
            let mut pending = vec![rpath::normalize(source)];
            while let Some(path) = pending.pop() {
                let meta = self
                    .sftp
                    .symlink_metadata(&path)
                    .await
                    .map_err(|e| err("Stat", &path, e))?;
                if meta.file_type().is_symlink() {
                    return Err("source contains a link; move not attempted".into());
                }
                if meta.is_dir() {
                    for entry in self
                        .sftp
                        .read_dir(&path)
                        .await
                        .map_err(|e| err("List", &path, e))?
                    {
                        let name = entry.file_name();
                        if name != "." && name != ".." {
                            pending.push(rpath::join(&path, &name));
                        }
                    }
                }
                entries.insert(
                    path,
                    (
                        meta.is_dir(),
                        if meta.is_dir() { None } else { meta.size },
                        meta.mtime,
                    ),
                );
            }
            Ok(RemoteSourceSnapshot {
                root: rpath::normalize(source),
                entries,
            })
        })
    }
    pub(super) fn remove_snapshot(&self, snapshot: RemoteSourceSnapshot) -> Result<(), String> {
        if self.snapshot_source(&snapshot.root)? != snapshot {
            return Err("copy completed, remote source changed; source retained".into());
        }
        runtime().block_on(async {
            for (path, (directory, _, _)) in snapshot.entries.iter().rev() {
                let result = if *directory {
                    self.sftp.remove_dir(path).await
                } else {
                    self.sftp.remove_file(path).await
                };
                result.map_err(|e| err("Copy completed, source removal", path, e))?;
            }
            Ok(())
        })
    }
}
