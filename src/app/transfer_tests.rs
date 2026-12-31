use super::*;

fn transfer(mode: ClipMode, started: Instant) -> (ActiveTransfer, mpsc::Sender<TransferMessage>) {
    let (tx, rx) = mpsc::channel();
    let mut transfer = ActiveTransfer::new(mode, Arc::new(AtomicBool::new(false)), rx);
    transfer.started_at = started;
    (transfer, tx)
}

#[test]
fn copy_and_move_use_the_shared_delayed_animation() {
    let now = Instant::now();
    for (mode, label) in [(ClipMode::Copy, "Copying..."), (ClipMode::Cut, "Moving...")] {
        let (transfer, _tx) = transfer(mode, now);
        assert_eq!(transfer.status_at(now + Duration::from_millis(199)), None);
        for (ms, symbol) in [(200, '|'), (350, '/'), (500, '-'), (650, '\\'), (800, '|')] {
            assert_eq!(
                transfer.status_at(now + Duration::from_millis(ms)),
                Some(format!("{symbol} {label}"))
            );
        }
    }
}

#[test]
fn cancellation_acknowledges_immediately_and_stays_visible() {
    let now = Instant::now();
    let (transfer, _tx) = transfer(ClipMode::Copy, now);
    transfer.cancel_flag.store(true, Ordering::Relaxed);
    assert_eq!(transfer.status_at(now), Some("Cancelling...".into()));
    assert_eq!(
        transfer.status_at(now + Duration::from_millis(350)),
        Some("/ Cancelling...".into())
    );
}

#[test]
fn prompt_is_immediate_and_choices_still_reach_the_worker() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    let (active, tx) = transfer(ClipMode::Copy, Instant::now());
    app.active_transfer = Some(active);
    let (reply_tx, reply_rx) = mpsc::channel();
    tx.send(TransferMessage::ConflictPrompt {
        file_name: "日本語.txt".into(),
        reply_tx,
    })
    .unwrap();
    app.poll_active_transfer();
    assert_eq!(
        app.background_status(),
        Some("Waiting for confirmation...".into())
    );
    app.handle_key_event(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(reply_rx.recv().unwrap(), ConflictChoice::Skip);
    assert!(app
        .active_transfer
        .as_ref()
        .unwrap()
        .conflict_prompt
        .is_none());
    app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app
        .active_transfer
        .as_ref()
        .unwrap()
        .cancel_flag
        .load(Ordering::Relaxed));
}

#[test]
fn fast_completion_and_disconnect_leave_no_busy_status() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    for disconnected in [false, true] {
        let (active, tx) = transfer(ClipMode::Copy, Instant::now());
        app.active_transfer = Some(active);
        if !disconnected {
            tx.send(TransferMessage::Finished {
                skipped: 0,
                succeeded: 1,
                failed: 0,
                cancelled: false,
                error_msg: None,
                is_cut: false,
            })
            .unwrap();
        }
        drop(tx);
        app.poll_active_transfer();
        assert!(app.active_transfer.is_none());
        assert_eq!(app.background_status(), None);
        assert!(app.status_message.contains(if disconnected {
            "disconnected"
        } else {
            "1 succeeded"
        }));
    }
    app.handle_key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
    assert!(app.should_quit);
}

#[test]
fn transfer_blocks_other_actions_and_renders_on_small_screens() {
    use ratatui::{backend::TestBackend, Terminal};
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    for mode in [ClipMode::Copy, ClipMode::Cut] {
        let (active, _tx) = transfer(mode, Instant::now() - Duration::from_millis(200));
        app.active_transfer = Some(active);
        app.execute_action(ActionId::ZipCreate);
        app.execute_action(ActionId::DeletePermanent);
        app.handle_key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(!app.should_quit);
        assert_eq!(app.overlay, OverlayMode::None);
        for (width, height) in [(80, 24), (18, 6)] {
            app.update_viewport_size(width, height);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|f| crate::tui::draw(f, &app)).unwrap();
            let buffer = terminal.backend().buffer();
            let status: String = (0..width)
                .map(|x| buffer[(x, height - 1)].symbol())
                .collect();
            assert!(status.contains(if mode == ClipMode::Copy {
                "Copying..."
            } else {
                "Moving..."
            }));
            let body: String = (0..height - 1)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .map(|pos| buffer[pos].symbol())
                .collect();
            assert!(!body.contains("Copying...") && !body.contains("Moving..."));
        }
    }
}

#[test]
fn remote_move_has_the_same_label_and_its_own_completion_policy() {
    let now = Instant::now();
    let (_tx, rx) = mpsc::channel();
    let mut active = ActiveTransfer::remote_move(Arc::new(AtomicBool::new(false)), rx);
    active.started_at = now;
    assert!(active.is_remote_move());
    assert_eq!(
        active.status_at(now + Duration::from_millis(200)),
        Some("| Moving...".into())
    );
}

#[test]
fn skipped_transfer_never_removes_the_source_and_cleanup_failure_is_not_success() {
    use crate::remote::TransferStats;
    let mut tally = TransferTally::default();
    tally.record(
        Ok(TransferStats {
            skipped: 1,
            ..Default::default()
        }),
        true,
        || panic!("skip must not remove source"),
    );
    assert_eq!((tally.succeeded, tally.failed, tally.skipped), (0, 0, 1));
    tally.record(
        Ok(TransferStats {
            files: 1,
            ..Default::default()
        }),
        true,
        || Err("source locked".into()),
    );
    assert_eq!((tally.succeeded, tally.failed), (0, 1));
    assert_eq!(tally.error.as_deref(), Some("source locked"));
}

#[test]
fn internal_remote_clipboard_is_not_shadowed_by_stale_windows_files() {
    use crate::fs_ops::os_clipboard::{ClipboardEffect, OsClipboardPayload};
    let internal = FileClipboard {
        mode: ClipMode::Cut,
        items: vec![ClipboardItem::Remote {
            profile_id: "test".into(),
            path: "/remote.txt".into(),
        }],
    };
    let os = || {
        Some(OsClipboardPayload {
            paths: vec![PathBuf::from("C:\\external.txt")],
            effect: ClipboardEffect::Copy,
        })
    };
    let chosen = FileClipboard::for_paste(Some(&internal), Some(10), 10, os()).unwrap();
    assert!(matches!(&chosen.items[0], ClipboardItem::Remote { .. }));
    let changed = FileClipboard::for_paste(Some(&internal), Some(10), 11, os()).unwrap();
    assert!(matches!(&changed.items[0], ClipboardItem::Local(_)));
    assert!(FileClipboard::for_paste(Some(&internal), Some(10), 11, None).is_none());
}
