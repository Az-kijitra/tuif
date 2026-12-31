//! Paste into a remote (SFTP) folder: rename within the server, upload, or remote-to-remote copy.

use super::*;

impl AppState {
    pub(super) fn paste_to_remote(
        &mut self,
        clip: FileClipboard,
        profile_id: String,
        dest_rdir: String,
    ) {
        let Some(session) = self
            .remote_session
            .as_ref()
            .filter(|s| s.profile.id == profile_id)
            .cloned()
        else {
            self.status_message = "Remote session is not active for destination".to_string();
            return;
        };

        // Check if this is a simple intra-remote Cut (rename)
        let is_pure_remote_cut = clip.mode == ClipMode::Cut
            && clip.items.iter().all(|item| match item {
                ClipboardItem::Remote { profile_id: p, .. } => p == &profile_id,
                _ => false,
            });

        // All transfer paths, including server-side renames, run off the UI thread.
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let is_cut = clip.mode == ClipMode::Cut;
        let cancel_clone = Arc::clone(&cancel_flag);
        let items = clip.items.clone();
        let target_dir = dest_rdir.clone();

        let active = if is_pure_remote_cut {
            ActiveTransfer::remote_move(Arc::clone(&cancel_flag), rx)
        } else {
            ActiveTransfer::new(clip.mode, Arc::clone(&cancel_flag), rx)
        };
        std::thread::spawn(move || {
            let mut tally = TransferTally::default();
            let policy = std::sync::Mutex::new(ConflictPolicy::Ask);
            for item in &items {
                if cancel_clone.load(Ordering::Relaxed) {
                    break;
                }
                match item {
                    ClipboardItem::Local(local) => {
                        let name = local
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let target = rpath::join(&target_dir, &name);
                        let snapshot = if is_cut {
                            crate::fs_ops::source_snapshot::SourceSnapshot::capture(local).map(Some)
                        } else {
                            Ok(None)
                        };
                        let result = snapshot.as_ref().map_err(Clone::clone).and_then(|_| {
                            session.upload_with_progress(
                                local,
                                &target,
                                &cancel_clone,
                                |_| {},
                                |name| resolve_conflict(&policy, name, &tx),
                            )
                        });
                        tally.record(
                            result,
                            is_cut && !cancel_clone.load(Ordering::Relaxed),
                            || snapshot?.ok_or("missing source snapshot")?.remove(),
                        );
                    }
                    ClipboardItem::Remote { profile_id, path }
                        if profile_id == &session.profile.id =>
                    {
                        let name = rpath::file_name(path);
                        let target = rpath::join(&target_dir, &name);
                        if is_cut {
                            let result =
                                session.move_with_conflict(path, &target, &cancel_clone, |name| {
                                    resolve_conflict(&policy, name, &tx)
                                });
                            tally.record(result, false, || Ok(()));
                        } else {
                            // An exclusive directory prevents stale data or another copy being mixed in.
                            let result = (|| {
                                if rpath::normalize(path) == rpath::normalize(&target)
                                    || rpath::is_same_or_descendant(&target, path)
                                {
                                    return Err("cannot copy a remote item onto/into itself".into());
                                }
                                let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
                                let staged = temp.path().join("item");
                                let downloaded = session.download_with_progress(
                                    path,
                                    &staged,
                                    &cancel_clone,
                                    |_| {},
                                    |_| ConflictChoice::Cancel,
                                )?;
                                if downloaded.skipped > 0 {
                                    return Err("remote copy staging incomplete".into());
                                }
                                session.upload_with_progress(
                                    &staged,
                                    &target,
                                    &cancel_clone,
                                    |_| {},
                                    |name| resolve_conflict(&policy, name, &tx),
                                )
                            })();
                            tally.record(result, false, || Ok(()));
                        }
                    }
                    _ => tally.record(
                        Err("source remote session is not active".into()),
                        false,
                        || Ok(()),
                    ),
                }
            }
            tally.finish(&tx, cancel_clone.load(Ordering::Relaxed), is_cut);
        });

        self.active_transfer = Some(active);
    }
}
