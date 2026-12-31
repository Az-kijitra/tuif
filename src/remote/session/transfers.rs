//! File transfer transport; source removal belongs to the caller after completion.
use super::*;

pub(super) struct Transfers<'a> {
    pub sftp: &'a SftpSession,
}
impl Transfers<'_> {
    /// Downloads `remote` (file or directory tree) to exactly `local_dest`.
    pub fn download(&self, remote: &str, local_dest: &Path) -> Result<TransferStats, String> {
        let cancel = AtomicBool::new(false);
        self.download_with_progress(
            remote,
            local_dest,
            &cancel,
            |_| {},
            |_| ConflictChoice::Overwrite,
        )
    }

    /// Downloads `remote` to `local_dest` with cancellation, conflict resolution, and progress reporting.
    pub fn download_with_progress<F, C>(
        &self,
        remote: &str,
        local_dest: &Path,
        cancel: &AtomicBool,
        mut on_progress: F,
        mut on_conflict: C,
    ) -> Result<TransferStats, String>
    where
        F: FnMut(&ProgressUpdate),
        C: FnMut(&str) -> ConflictChoice,
    {
        runtime().block_on(async {
            let mut stats = TransferStats::default();
            let mut cx = TransferContext {
                cancel,
                on_progress: &mut on_progress,
                on_conflict: &mut on_conflict,
            };
            let meta = self
                .sftp
                .symlink_metadata(remote)
                .await
                .map_err(|e| err("Stat", remote, e))?;
            if meta.file_type().is_symlink() {
                return Err("transfer of symbolic links is not supported".into());
            }
            if !meta.is_dir() {
                self.download_file_with_progress(
                    remote,
                    local_dest,
                    meta.size.unwrap_or(0),
                    meta.mtime,
                    &mut stats,
                    &mut cx,
                )
                .await?;
                return Ok(stats);
            }
            let mut stack = vec![(rpath::normalize(remote), local_dest.to_path_buf())];
            while let Some((rdir, ldir)) = stack.pop() {
                if cx.cancel.load(Ordering::Relaxed) {
                    return Err("Transfer cancelled by user".to_string());
                }
                std::fs::create_dir_all(&ldir)
                    .map_err(|e| err("Create folder", &ldir.display().to_string(), e))?;
                stats.dirs += 1;
                let rd = self
                    .sftp
                    .read_dir(rdir.clone())
                    .await
                    .map_err(|e| err("List", &rdir, e))?;
                let mut names = std::collections::HashSet::new();
                for de in rd {
                    if cx.cancel.load(Ordering::Relaxed) {
                        return Err("Transfer cancelled by user".to_string());
                    }
                    let name = de.file_name();
                    if name == "." || name == ".." {
                        continue;
                    }
                    if !names.insert(name.to_lowercase()) {
                        return Err(format!("remote names collide on Windows: {name}"));
                    }
                    let rchild = rpath::join(&rdir, &name);
                    let lchild = ldir.join(checked_windows_name(&name)?);
                    let m = de.metadata();
                    if m.file_type().is_symlink() {
                        return Err(format!("symbolic link not transferred: {rchild}"));
                    }
                    if m.is_dir() {
                        stack.push((rchild, lchild));
                    } else {
                        self.download_file_with_progress(
                            &rchild,
                            &lchild,
                            m.size.unwrap_or(0),
                            m.mtime,
                            &mut stats,
                            &mut cx,
                        )
                        .await?;
                    }
                }
            }
            Ok(stats)
        })
    }

    async fn download_file_with_progress<F, C>(
        &self,
        remote: &str,
        local: &Path,
        file_size: u64,
        mtime: Option<u32>,
        stats: &mut TransferStats,
        cx: &mut TransferContext<'_, F, C>,
    ) -> Result<(), String>
    where
        F: FnMut(&ProgressUpdate),
        C: FnMut(&str) -> ConflictChoice,
    {
        let fname = rpath::file_name(remote);

        // Check for conflict before opening/overwriting local file
        let overwrite = std::fs::symlink_metadata(local).is_ok();
        if overwrite {
            match (cx.on_conflict)(&fname) {
                ConflictChoice::Overwrite | ConflictChoice::OverwriteAll => {}
                ConflictChoice::Skip | ConflictChoice::SkipAll => {
                    stats.skipped += 1;
                    return Ok(());
                }
                ConflictChoice::Cancel => {
                    cx.cancel.store(true, Ordering::Relaxed);
                    return Err("Transfer cancelled by user".to_string());
                }
            }
        }

        let mut rf = self
            .sftp
            .open(remote)
            .await
            .map_err(|e| err("Open", remote, e))?;
        if let Some(parent) = local.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut temp = crate::fs_ops::safe_file::stage(local).map_err(|e| e.to_string())?;
        let lf = temp.as_file_mut();
        let mut buf = vec![0u8; CHUNK];
        let mut file_transferred = 0u64;
        let mut last_update = std::time::Instant::now();

        (cx.on_progress)(&ProgressUpdate {
            file_name: fname.clone(),
            file_bytes_transferred: 0,
            file_total_bytes: file_size,
            completed_files: stats.files as usize,
            total_bytes_transferred: stats.bytes,
        });

        loop {
            if cx.cancel.load(Ordering::Relaxed) {
                return Err("Transfer cancelled by user".to_string());
            }
            let n = rf
                .read(&mut buf)
                .await
                .map_err(|e| err("Download", remote, e))?;
            if n == 0 {
                break;
            }
            if let Err(e) = lf.write_all(&buf[..n]) {
                return Err(err("Write", &local.display().to_string(), e));
            }
            stats.bytes += n as u64;
            file_transferred += n as u64;

            let now = std::time::Instant::now();
            if now.duration_since(last_update) >= Duration::from_millis(50) {
                last_update = now;
                (cx.on_progress)(&ProgressUpdate {
                    file_name: fname.clone(),
                    file_bytes_transferred: file_transferred,
                    file_total_bytes: file_size,
                    completed_files: stats.files as usize,
                    total_bytes_transferred: stats.bytes,
                });
            }
        }
        rf.shutdown().await.map_err(|e| err("Close", remote, e))?;
        if file_transferred != file_size {
            return Err(format!("incomplete download: {remote}"));
        }
        if cx.cancel.load(Ordering::Relaxed) {
            return Err("Transfer cancelled by user".into());
        }
        if let Some(secs) = mtime {
            let _ = lf.set_modified(UNIX_EPOCH + Duration::from_secs(u64::from(secs)));
        }
        crate::fs_ops::safe_file::commit(temp, local, overwrite).map_err(|e| e.to_string())?;
        stats.files += 1;

        (cx.on_progress)(&ProgressUpdate {
            file_name: fname,
            file_bytes_transferred: file_transferred,
            file_total_bytes: file_size,
            completed_files: stats.files as usize,
            total_bytes_transferred: stats.bytes,
        });

        Ok(())
    }
}

pub(crate) fn checked_windows_name(name: &str) -> Result<String, String> {
    if sanitize_windows_name(name) != name
        || crate::fs_ops::name_validation::validate_name(name).is_err()
    {
        Err(format!(
            "remote name cannot be safely represented on Windows: {name}"
        ))
    } else {
        Ok(name.to_owned())
    }
}
