//! Paste remote (SFTP) items into a local folder.

use super::*;

impl AppState {
    pub(super) fn paste_remote_to_local(
        &mut self,
        clip: FileClipboard,
        dest_dir: PathBuf,
        remote_downloads: Vec<(String, String)>,
    ) {
        // The worker sends only conflicts and the final result.
        let Some(session) = self
            .remote_session
            .as_ref()
            .filter(|s| remote_downloads.iter().all(|(pid, _)| &s.profile.id == pid))
            .cloned()
        else {
            self.status_message = "Active remote session does not match download items".to_string();
            return;
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let is_cut = clip.mode == ClipMode::Cut;
        let cancel_clone = Arc::clone(&cancel_flag);
        let dest_clone = dest_dir.clone();

        let active = ActiveTransfer::new(clip.mode, Arc::clone(&cancel_flag), rx);
        std::thread::spawn(move || {
            let mut tally = TransferTally::default();
            let policy = std::sync::Mutex::new(ConflictPolicy::Ask);

            for (_, rpath) in &remote_downloads {
                if cancel_clone.load(Ordering::Relaxed) {
                    break;
                }
                let fname = rpath::file_name(rpath);
                let local_target = match session::checked_windows_name(&fname) {
                    Ok(name) => dest_clone.join(name),
                    Err(error) => {
                        tally.record(Err(error), false, || Ok(()));
                        continue;
                    }
                };
                let tx_clone = tx.clone();
                let cancel_ref = &cancel_clone;

                let snapshot = if is_cut {
                    session.snapshot_source(rpath).map(Some)
                } else {
                    Ok(None)
                };
                let res = snapshot.as_ref().map_err(Clone::clone).and_then(|_| {
                    session.download_with_progress(
                        rpath,
                        &local_target,
                        cancel_ref,
                        |_| {},
                        |f| resolve_conflict(&policy, f, &tx_clone),
                    )
                });
                tally.record(res, is_cut && !cancel_clone.load(Ordering::Relaxed), || {
                    session.remove_snapshot(snapshot?.ok_or("missing source snapshot")?)
                });
            }
            tally.finish(&tx, cancel_clone.load(Ordering::Relaxed), is_cut);
        });

        self.active_transfer = Some(active);
    }
}
