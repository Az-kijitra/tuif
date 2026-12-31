//! Copy, cut, paste and delete.

use super::*;

impl AppState {
    pub(super) fn execute_file_op_action(&mut self, action: ActionId) {
        match action {
            ActionId::Copy => {
                let targets = self.operation_targets_clipboard();
                if !targets.is_empty() {
                    let count = targets.len();
                    let local_paths: Vec<PathBuf> = targets
                        .iter()
                        .filter_map(|t| match t {
                            ClipboardItem::Local(p) => Some(p.clone()),
                            ClipboardItem::Remote { .. } => None,
                        })
                        .collect();
                    self.clipboard_exported = !local_paths.is_empty()
                        && local_paths.len() == targets.len()
                        && crate::fs_ops::os_clipboard::set_os_clipboard_files(
                            &local_paths,
                            crate::fs_ops::os_clipboard::ClipboardEffect::Copy,
                        );
                    self.clipboard_sequence = Some(crate::fs_ops::os_clipboard::sequence_number());
                    self.clipboard = Some(FileClipboard {
                        mode: ClipMode::Copy,
                        items: targets,
                    });
                    self.status_message = format!("Yanked {count} item(s) (press p to paste)");
                }
            }
            ActionId::Cut => {
                let targets = self.operation_targets_clipboard();
                if !targets.is_empty() {
                    let count = targets.len();
                    let local_paths: Vec<PathBuf> = targets
                        .iter()
                        .filter_map(|t| match t {
                            ClipboardItem::Local(p) => Some(p.clone()),
                            ClipboardItem::Remote { .. } => None,
                        })
                        .collect();
                    self.clipboard_exported = !local_paths.is_empty()
                        && local_paths.len() == targets.len()
                        && crate::fs_ops::os_clipboard::set_os_clipboard_files(
                            &local_paths,
                            crate::fs_ops::os_clipboard::ClipboardEffect::Move,
                        );
                    self.clipboard_sequence = Some(crate::fs_ops::os_clipboard::sequence_number());
                    self.clipboard = Some(FileClipboard {
                        mode: ClipMode::Cut,
                        items: targets,
                    });
                    self.status_message = format!("Cut {count} item(s) (press p to move)");
                }
            }
            ActionId::Paste => {
                let sequence = crate::fs_ops::os_clipboard::sequence_number();
                let os_clip = crate::fs_ops::os_clipboard::get_os_clipboard_files();
                if sequence != crate::fs_ops::os_clipboard::sequence_number() {
                    self.status_message = "Clipboard changed; retry paste".into();
                    return;
                }
                let clip_to_paste = FileClipboard::for_paste(
                    self.clipboard.as_ref(),
                    self.clipboard_sequence,
                    sequence,
                    os_clip,
                );

                let Some(clip) = clip_to_paste else {
                    self.status_message = "Clipboard is empty".to_string();
                    return;
                };
                let os_sequence = clip
                    .items
                    .iter()
                    .all(|i| matches!(i, ClipboardItem::Local(_)))
                    .then_some(sequence)
                    .filter(|_| {
                        self.clipboard_sequence != Some(sequence) || self.clipboard_exported
                    });
                self.execute_paste(clip, os_sequence);
            }
            ActionId::Delete | ActionId::DeletePermanent => {
                let targets = self.operation_targets_clipboard();
                if targets.is_empty() {
                    return;
                }
                let mut remote_targets = Vec::new();
                let mut local_targets = Vec::new();
                for t in targets {
                    match t {
                        ClipboardItem::Local(p) => local_targets.push(p),
                        ClipboardItem::Remote { path, .. } => remote_targets.push(path),
                    }
                }

                if !remote_targets.is_empty() {
                    self.request_delete(DeleteRequest::Remote {
                        targets: remote_targets,
                    });
                } else if !local_targets.is_empty() {
                    let permanent =
                        action == ActionId::DeletePermanent || !self.general.delete_to_trash;
                    self.request_delete(DeleteRequest::Local {
                        permanent,
                        targets: local_targets,
                    });
                }
            }
            _ => unreachable!("routed by execute_action"),
        }
    }
}
