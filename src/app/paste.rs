//! Copy / move / paste between local and remote, conflict resolution, busy display.

use super::*;

mod download;
mod local;
mod upload;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConflictPolicy {
    Ask,
    OverwriteAll,
    SkipAll,
}

pub(super) fn resolve_conflict(
    policy: &std::sync::Mutex<ConflictPolicy>,
    file_name: &str,
    tx: &mpsc::Sender<TransferMessage>,
) -> ConflictChoice {
    let Ok(pol) = policy.lock() else {
        return ConflictChoice::Cancel;
    };
    match *pol {
        ConflictPolicy::OverwriteAll => ConflictChoice::Overwrite,
        ConflictPolicy::SkipAll => ConflictChoice::Skip,
        ConflictPolicy::Ask => {
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx
                .send(TransferMessage::ConflictPrompt {
                    file_name: file_name.to_string(),
                    reply_tx,
                })
                .is_err()
            {
                return ConflictChoice::Cancel;
            }
            drop(pol);
            match reply_rx.recv() {
                Ok(ConflictChoice::Overwrite) => ConflictChoice::Overwrite,
                Ok(ConflictChoice::Skip) => ConflictChoice::Skip,
                Ok(ConflictChoice::OverwriteAll) => {
                    let Ok(mut policy) = policy.lock() else {
                        return ConflictChoice::Cancel;
                    };
                    *policy = ConflictPolicy::OverwriteAll;
                    ConflictChoice::Overwrite
                }
                Ok(ConflictChoice::SkipAll) => {
                    let Ok(mut policy) = policy.lock() else {
                        return ConflictChoice::Cancel;
                    };
                    *policy = ConflictPolicy::SkipAll;
                    ConflictChoice::Skip
                }
                Ok(ConflictChoice::Cancel) | Err(_) => ConflictChoice::Cancel,
            }
        }
    }
}

/// A top-level move succeeds only after its full transfer and source removal.
#[derive(Default)]
struct TransferTally {
    succeeded: usize,
    failed: usize,
    skipped: usize,
    error: Option<String>,
}
impl TransferTally {
    fn record(
        &mut self,
        result: Result<crate::remote::TransferStats, String>,
        is_cut: bool,
        cleanup: impl FnOnce() -> Result<(), String>,
    ) {
        let result = result.and_then(|stats| {
            if stats.skipped > 0 {
                return Ok(false);
            }
            if is_cut {
                cleanup()?;
            }
            Ok(true)
        });
        match result {
            Ok(true) => self.succeeded += 1,
            Ok(false) => self.skipped += 1,
            Err(error) => {
                self.failed += 1;
                if self.error.is_none() {
                    self.error = Some(error);
                }
            }
        }
    }
    fn finish(self, tx: &mpsc::Sender<TransferMessage>, cancelled: bool, is_cut: bool) {
        let _ = tx.send(TransferMessage::Finished {
            succeeded: self.succeeded,
            failed: self.failed,
            skipped: self.skipped,
            cancelled,
            error_msg: self.error,
            is_cut,
        });
    }
}

impl AppState {
    pub fn poll_active_transfer(&mut self) {
        let Some(transfer) = self.active_transfer.as_mut() else {
            return;
        };
        let remote_move = transfer.is_remote_move();
        let clipboard_sequence = transfer.clipboard_sequence;
        let (succeeded, failed, skipped, cancelled, error_msg, is_cut) = loop {
            match transfer.rx.try_recv() {
                Ok(TransferMessage::Progress(progress)) => {
                    transfer.progress = Some(progress);
                }
                Ok(TransferMessage::ConflictPrompt {
                    file_name,
                    reply_tx,
                }) => {
                    transfer.conflict_prompt = Some(ConflictPromptData {
                        file_name,
                        reply_tx,
                        cursor: 0,
                    });
                    return;
                }
                Ok(TransferMessage::Finished {
                    succeeded,
                    failed,
                    skipped,
                    cancelled,
                    error_msg,
                    is_cut,
                }) => break (succeeded, failed, skipped, cancelled, error_msg, is_cut),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.active_transfer = None;
                    self.reload_dir();
                    self.status_message = "Transfer aborted (worker disconnected)".to_string();
                    return;
                }
            }
        };
        self.active_transfer = None;
        let error_msg_is_none = error_msg.is_none();
        let mut message = if cancelled {
            format!("Transfer cancelled ({succeeded} completed)")
        } else if remote_move {
            format!("Remote paste complete: {succeeded} succeeded / {failed} failed")
        } else {
            format!("Transfer complete: {succeeded} succeeded / {failed} failed")
        };
        if !cancelled {
            if let Some(error) = error_msg {
                message.push_str(&format!(" | {error}"));
            }
        }
        if skipped > 0 {
            message.push_str(&format!(" / {skipped} skipped (source retained)"));
        }
        if is_cut && !cancelled && failed == 0 && skipped == 0 && error_msg_is_none {
            self.clipboard = None;
            self.clipboard_sequence = None;
            self.clipboard_exported = false;
            if let Some(sequence) = clipboard_sequence {
                crate::fs_ops::os_clipboard::clear_if_unchanged(sequence);
            }
        }
        self.reload_dir();
        self.status_message = message;
    }

    pub(super) fn execute_paste(&mut self, clip: FileClipboard, clipboard_sequence: Option<u32>) {
        if self.active_transfer.is_some() || self.is_operation_running() {
            self.status_message = "Another transfer is currently in progress".to_string();
            return;
        }

        let dest = self.target_destination();
        match dest {
            TargetDestination::Local(dest_dir) => {
                let mut local_items = Vec::new();
                let mut remote_downloads = Vec::new();
                for item in &clip.items {
                    match item {
                        ClipboardItem::Local(p) => local_items.push(p.clone()),
                        ClipboardItem::Remote { profile_id, path } => {
                            remote_downloads.push((profile_id.clone(), path.clone()));
                        }
                    }
                }

                // If only local items exist, copy/move them in background with conflict resolution
                if remote_downloads.is_empty() {
                    if local_items.is_empty() {
                        return;
                    }
                    self.paste_local_to_local(clip, dest_dir, local_items);
                } else if !local_items.is_empty() {
                    self.status_message =
                        "Mixed local/remote paste is not supported; nothing transferred".into();
                } else {
                    self.paste_remote_to_local(clip, dest_dir, remote_downloads);
                }
            }
            TargetDestination::Remote {
                profile_id,
                path: dest_rdir,
            } => self.paste_to_remote(clip, profile_id, dest_rdir),
        }
        if let Some(active) = self.active_transfer.as_mut() {
            active.clipboard_sequence = clipboard_sequence;
        }
    }
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
