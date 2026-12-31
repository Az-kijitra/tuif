//! Paste between local folders, with conflict resolution, cooperative cancellation,
//! and high-speed native/external backend dispatch.

use super::*;

impl AppState {
    pub(super) fn paste_local_to_local(
        &mut self,
        clip: FileClipboard,
        dest_dir: PathBuf,
        items: Vec<PathBuf>,
    ) {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let mode = clip.mode;
        let transfer_cfg = self.transfer.clone();
        let active = ActiveTransfer::new(mode, Arc::clone(&cancel_flag), rx);
        std::thread::spawn(move || {
            let policy = std::sync::Mutex::new(ConflictPolicy::Ask);
            let resolver = |item: &Path| {
                let name = item
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if !dest_dir.join(&name).exists() {
                    return transfer::ConflictResolution::Overwrite;
                }
                match resolve_conflict(&policy, &name, &tx) {
                    ConflictChoice::Overwrite | ConflictChoice::OverwriteAll => {
                        transfer::ConflictResolution::Overwrite
                    }
                    ConflictChoice::Skip | ConflictChoice::SkipAll => {
                        transfer::ConflictResolution::Skip
                    }
                    ConflictChoice::Cancel => {
                        cancel_flag.store(true, Ordering::Relaxed);
                        transfer::ConflictResolution::Reject
                    }
                }
            };
            let fast_mode = match mode {
                ClipMode::Copy => crate::fs_ops::fast_copy::FastTransferMode::Copy,
                ClipMode::Cut => crate::fs_ops::fast_copy::FastTransferMode::Move,
            };
            let tx_progress = tx.clone();
            let result = crate::fs_ops::external_transfer::dispatch_local_transfer(
                fast_mode,
                &items,
                &dest_dir,
                &transfer_cfg,
                resolver,
                &cancel_flag,
                move |progress| {
                    let _ = tx_progress.send(TransferMessage::Progress(progress));
                },
            );
            let summary = result.summary;
            let error_msg = summary
                .failures
                .first()
                .map(|e| format!("{} ({})", e.message, e.path.display()))
                .or(result.note);
            let _ = tx.send(TransferMessage::Finished {
                skipped: summary.skipped as usize,
                succeeded: summary.ok as usize,
                failed: summary.failed as usize,
                cancelled: cancel_flag.load(Ordering::Relaxed),
                error_msg,
                is_cut: mode == ClipMode::Cut,
            });
        });
        self.active_transfer = Some(active);
    }
}
