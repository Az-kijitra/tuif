//! Publish a complete remote file; retain/restore the old target on failure.
use super::transfers::Transfers;
use super::*;
use std::sync::atomic::AtomicU64;
static NEXT: AtomicU64 = AtomicU64::new(0);

impl Transfers<'_> {
    pub(super) async fn unused_remote_sibling(&self, target: &str) -> Result<String, String> {
        let parent = rpath::parent(target).ok_or("remote root cannot be replaced")?;
        for _ in 0..100 {
            let name = format!(
                ".tuif-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let candidate = rpath::join(&parent, &name);
            if !self
                .sftp
                .try_exists(&candidate)
                .await
                .map_err(|e| err("Stat", &candidate, e))?
            {
                return Ok(candidate);
            }
        }
        Err("cannot reserve remote temporary name".into())
    }

    pub(super) async fn publish_remote(
        &self,
        staged: &str,
        target: &str,
        overwrite: bool,
    ) -> Result<(), String> {
        if !overwrite {
            if self
                .sftp
                .try_exists(target)
                .await
                .map_err(|e| err("Stat", target, e))?
            {
                return Err(format!("destination appeared during transfer: {target}"));
            }
            return self
                .sftp
                .rename(staged, target)
                .await
                .map_err(|e| err("Commit", target, e));
        }
        let metadata = self
            .sftp
            .symlink_metadata(target)
            .await
            .map_err(|e| err("Stat", target, e))?;
        if metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(format!(
                "cannot replace a directory or symbolic link: {target}"
            ));
        }
        let backup = self.unused_remote_sibling(target).await?;
        self.sftp
            .rename(target, &backup)
            .await
            .map_err(|e| err("Backup", target, e))?;
        if let Err(error) = self.sftp.rename(staged, target).await {
            if let Err(restore) = self.sftp.rename(&backup, target).await {
                return Err(format!("commit failed: {error}; restore failed: {restore}; original retained at {backup}"));
            }
            return Err(err("Commit (original restored)", target, error));
        }
        self.sftp
            .remove_file(&backup)
            .await
            .map_err(|e| format!("copy committed but backup cleanup failed ({backup}): {e}"))
    }

    pub(super) fn move_remote<C>(
        &self,
        source: &str,
        target: &str,
        cancel: &AtomicBool,
        mut conflict: C,
    ) -> Result<TransferStats, String>
    where
        C: FnMut(&str) -> ConflictChoice,
    {
        runtime().block_on(async {
            let source_key = self
                .sftp
                .canonicalize(source)
                .await
                .map_err(|e| err("Resolve", source, e))?;
            let parent = rpath::parent(target).ok_or("cannot move onto remote root")?;
            let parent_key = self
                .sftp
                .canonicalize(parent)
                .await
                .map_err(|e| err("Resolve", target, e))?;
            let target_key = rpath::join(&parent_key, &rpath::file_name(target));
            if target_key == source_key {
                return Ok(TransferStats {
                    skipped: 1,
                    ..Default::default()
                });
            }
            let metadata = self
                .sftp
                .symlink_metadata(source)
                .await
                .map_err(|e| err("Stat", source, e))?;
            if metadata.is_dir() && rpath::is_same_or_descendant(&target_key, &source_key) {
                return Err("cannot move a folder into itself".into());
            }
            let overwrite = self
                .sftp
                .try_exists(&target_key)
                .await
                .map_err(|e| err("Stat", target, e))?;
            if overwrite {
                match conflict(&rpath::file_name(source)) {
                    ConflictChoice::Skip | ConflictChoice::SkipAll => {
                        return Ok(TransferStats {
                            skipped: 1,
                            ..Default::default()
                        })
                    }
                    ConflictChoice::Cancel => {
                        cancel.store(true, Ordering::Relaxed);
                        return Err("Transfer cancelled by user".into());
                    }
                    _ => {}
                }
                if metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(
                        "remote folder/link overwrite move is not supported; source preserved"
                            .into(),
                    );
                }
            }
            if cancel.load(Ordering::Relaxed) {
                return Err("Transfer cancelled by user".into());
            }
            self.publish_remote(source, &target_key, overwrite).await?;
            Ok(TransferStats {
                files: u64::from(!metadata.is_dir()),
                dirs: u64::from(metadata.is_dir()),
                ..Default::default()
            })
        })
    }
}
