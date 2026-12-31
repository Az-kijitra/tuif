//! Paste between local folders, with conflict resolution and cooperative cancellation.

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
            let cancel_check = || cancel_flag.load(Ordering::Relaxed);
            let summary = match mode {
                ClipMode::Copy => transfer::copy_batch_with_resolver(
                    &items,
                    &dest_dir,
                    resolver,
                    cancel_check,
                    |_| {},
                ),
                ClipMode::Cut => transfer::move_batch_with_resolver(
                    &items,
                    &dest_dir,
                    resolver,
                    cancel_check,
                    |_| {},
                ),
            };
            let _ = tx.send(TransferMessage::Finished {
                skipped: summary.skipped as usize,
                succeeded: summary.ok as usize,
                failed: summary.failed as usize,
                cancelled: cancel_check(),
                error_msg: summary
                    .failures
                    .first()
                    .map(|e| format!("{} ({})", e.message, e.path.display())),
                is_cut: mode == ClipMode::Cut,
            });
        });
        self.active_transfer = Some(active);
    }
}
