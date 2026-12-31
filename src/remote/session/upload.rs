//! Stage uploads, confirm conflicts, and publish only complete remote files.
use super::transfers::Transfers;
use super::*;
impl Transfers<'_> {
    /// Uploads `local` (file or directory tree) to exactly `remote_dest`.
    pub fn upload(&self, local: &Path, remote_dest: &str) -> Result<TransferStats, String> {
        let cancel = AtomicBool::new(false);
        self.upload_with_progress(
            local,
            remote_dest,
            &cancel,
            |_| {},
            |_| ConflictChoice::Overwrite,
        )
    }

    /// Uploads `local` to `remote_dest` with cancellation, conflict resolution, and progress reporting.
    pub fn upload_with_progress<F, C>(
        &self,
        local: &Path,
        remote_dest: &str,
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
            let meta = std::fs::symlink_metadata(local)
                .map_err(|e| err("Stat", &local.display().to_string(), e))?;
            if meta.file_type().is_symlink() {
                return Err("transfer of symbolic links is not supported".into());
            }
            if !meta.is_dir() {
                self.upload_file_with_progress(local, remote_dest, meta.len(), &mut stats, &mut cx)
                    .await?;
                return Ok(stats);
            }
            let mut stack = vec![(local.to_path_buf(), rpath::normalize(remote_dest))];
            while let Some((ldir, rdir)) = stack.pop() {
                if cx.cancel.load(Ordering::Relaxed) {
                    return Err("Transfer cancelled by user".to_string());
                }
                if !self
                    .sftp
                    .try_exists(rdir.clone())
                    .await
                    .map_err(|e| err("Stat", &rdir, e))?
                {
                    self.sftp
                        .create_dir(rdir.clone())
                        .await
                        .map_err(|e| err("Create folder", &rdir, e))?;
                }
                stats.dirs += 1;
                let rd = std::fs::read_dir(&ldir)
                    .map_err(|e| err("List", &ldir.display().to_string(), e))?;
                for de in rd {
                    let de = de.map_err(|e| e.to_string())?;
                    if cx.cancel.load(Ordering::Relaxed) {
                        return Err("Transfer cancelled by user".to_string());
                    }
                    let name = de.file_name().to_string_lossy().into_owned();
                    let lchild = de.path();
                    let rchild = rpath::join(&rdir, &name);
                    let metadata = std::fs::symlink_metadata(&lchild).map_err(|e| e.to_string())?;
                    if metadata.file_type().is_symlink() {
                        return Err(format!(
                            "symbolic link not transferred: {}",
                            lchild.display()
                        ));
                    }
                    if metadata.is_dir() {
                        stack.push((lchild, rchild));
                    } else {
                        let fsize = metadata.len();
                        self.upload_file_with_progress(
                            &lchild, &rchild, fsize, &mut stats, &mut cx,
                        )
                        .await?;
                    }
                }
            }
            Ok(stats)
        })
    }

    async fn upload_file_with_progress<F, C>(
        &self,
        local: &Path,
        remote: &str,
        file_size: u64,
        stats: &mut TransferStats,
        cx: &mut TransferContext<'_, F, C>,
    ) -> Result<(), String>
    where
        F: FnMut(&ProgressUpdate),
        C: FnMut(&str) -> ConflictChoice,
    {
        let fname = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| remote.to_string());

        // Check for conflict before opening/truncating remote file
        let overwrite = self
            .sftp
            .try_exists(remote)
            .await
            .map_err(|e| err("Stat", remote, e))?;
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

        let mut lf =
            std::fs::File::open(local).map_err(|e| err("Read", &local.display().to_string(), e))?;
        let staged = self.unused_remote_sibling(remote).await?;
        let mut rf = self
            .sftp
            .open_with_flags(
                &staged,
                OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
            )
            .await
            .map_err(|e| err("Create temporary file", &staged, e))?;
        let result: Result<(), String> = async {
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
                    let _ = rf.shutdown().await;
                    let _ = self.sftp.remove_file(staged.clone()).await;
                    return Err("Transfer cancelled by user".to_string());
                }
                let n = lf
                    .read(&mut buf)
                    .map_err(|e| err("Read", &local.display().to_string(), e))?;
                if n == 0 {
                    break;
                }
                if let Err(e) = rf.write_all(&buf[..n]).await {
                    let _ = rf.shutdown().await;
                    let _ = self.sftp.remove_file(staged.clone()).await;
                    return Err(err("Upload", remote, e));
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
            rf.shutdown()
                .await
                .map_err(|e| err("Close upload", remote, e))?;
            if file_transferred != file_size {
                return Err(format!("incomplete upload: {remote}"));
            }
            if cx.cancel.load(Ordering::Relaxed) {
                return Err("Transfer cancelled by user".into());
            }
            // Preserve the modification time (best effort, like WinSCP's default).
            if let Ok(modified) = std::fs::metadata(local).and_then(|m| m.modified()) {
                if let Ok(d) = modified.duration_since(SystemTime::UNIX_EPOCH) {
                    let secs = d.as_secs().min(u64::from(u32::MAX)) as u32;
                    let attrs = FileAttributes {
                        atime: Some(secs),
                        mtime: Some(secs),
                        ..FileAttributes::empty()
                    };
                    let _ = self.sftp.set_metadata(&staged, attrs).await;
                }
            }
            self.publish_remote(&staged, remote, overwrite).await?;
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
        .await;
        if result.is_err() {
            let _ = rf.shutdown().await;
            let _ = self.sftp.remove_file(&staged).await;
        }
        result
    }
}
