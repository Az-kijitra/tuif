use super::*;
use ratatui::{backend::TestBackend, Terminal};

fn pending(app: &mut AppState, started: Instant) -> mpsc::Sender<String> {
    let (tx, rx) = mpsc::channel();
    app.background_operation = Some(BackgroundOperation {
        started,
        kind: OperationKind::Delete,
        rx,
    });
    tx
}

#[test]
fn spinner_is_delayed_and_cycles_without_sleeping() {
    let now = Instant::now();
    let (_tx, rx) = mpsc::channel();
    let operation = BackgroundOperation {
        started: now,
        kind: OperationKind::Delete,
        rx,
    };
    for ms in [0, 100, 199] {
        assert_eq!(operation.status_at(now + Duration::from_millis(ms)), None);
    }
    for (ms, expected) in [(200, '|'), (350, '/'), (500, '-'), (650, '\\'), (800, '|')] {
        assert_eq!(
            operation.status_at(now + Duration::from_millis(ms)),
            Some(format!("{expected} Deleting..."))
        );
    }
}

#[test]
fn quick_completion_does_not_show_spinner() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    let tx = pending(&mut app, Instant::now());
    tx.send("Delete complete: 1 succeeded / 0 failed".into())
        .unwrap();
    app.poll_background_operation();
    assert!(!app.is_operation_running());
    assert_eq!(app.background_status(), None);
    assert_eq!(
        app.status_message,
        "Delete complete: 1 succeeded / 0 failed"
    );
}

#[test]
fn busy_blocks_inputs_but_can_render_and_resize() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("keep.txt"), "keep").unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    let _tx = pending(&mut app, Instant::now() - Duration::from_millis(200));
    let current = app.current_dir.clone();
    for code in [
        KeyCode::Char('q'),
        KeyCode::Esc,
        KeyCode::Char('D'),
        KeyCode::Enter,
    ] {
        app.handle_key_event(KeyEvent::new(code, KeyModifiers::NONE));
    }
    app.execute_action(ActionId::DeletePermanent);
    app.execute_action(ActionId::GoParent);
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 1,
        row: 2,
        modifiers: KeyModifiers::NONE,
    });
    assert!(!app.should_quit);
    assert_eq!(app.current_dir, current);
    assert!(matches!(app.overlay, OverlayMode::None));
    assert!(root.path().join("keep.txt").exists());
    for (width, height) in [(80, 24), (18, 6)] {
        app.update_viewport_size(width, height);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| crate::tui::draw(f, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        let line: String = (0..width)
            .map(|x| buffer[(x, height - 1)].symbol())
            .collect();
        assert!(line.contains("Deleting..."), "{line}");
    }
}

#[test]
fn disconnected_worker_unblocks_and_reports_failure() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    drop(pending(&mut app, Instant::now()));
    app.poll_background_operation();
    assert!(!app.is_operation_running());
    assert_eq!(app.status_message, "Operation failed (worker disconnected)");
    app.handle_key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
    assert!(app.should_quit);
}

#[test]
fn work_runs_off_ui_thread_and_only_one_operation_can_start() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    app.start_background_operation(OperationKind::Delete, move || {
        started_tx.send(std::thread::current().id()).unwrap();
        release_rx.recv().unwrap();
        "finished".into()
    });
    assert_ne!(
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        std::thread::current().id()
    );
    app.start_background_operation(OperationKind::ZipCreate, || panic!("must not start"));
    app.poll_background_operation();
    assert!(app.is_operation_running());
    release_tx.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.is_operation_running() {
        assert!(Instant::now() < deadline);
        app.poll_background_operation();
        std::thread::yield_now();
    }
    assert_eq!(app.status_message, "finished");
}

#[test]
fn invalid_local_paths_and_missing_remote_session_do_not_start_workers() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    app.start_local_delete(vec![PathBuf::from("relative.txt")], true);
    assert!(!app.is_operation_running());
    assert!(app.status_message.contains("absolute"));
    app.start_remote_delete(vec!["/file".into()]);
    assert!(!app.is_operation_running());
    assert!(app.status_message.contains("not connected"));
}

#[test]
fn zip_completion_and_worker_failure_preserve_selection() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("keep.txt");
    std::fs::write(&source, "keep").unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    for kind in [OperationKind::ZipCreate, OperationKind::ZipExtract] {
        for disconnected in [false, true] {
            app.selected_paths.insert(source.clone());
            let tx = pending(&mut app, Instant::now());
            app.background_operation.as_mut().unwrap().kind = kind;
            if !disconnected {
                tx.send("finished".into()).unwrap();
            }
            drop(tx);
            app.poll_background_operation();
            assert!(!app.is_operation_running());
            assert!(app.selected_paths.contains(&source));
        }
    }
}

#[test]
fn zip_busy_status_renders_and_blocks_operations_on_small_screens() {
    let root = tempfile::tempdir().unwrap();
    let mut app = AppState::new(root.path().to_path_buf());
    for kind in [OperationKind::ZipCreate, OperationKind::ZipExtract] {
        let _tx = pending(&mut app, Instant::now() - Duration::from_millis(200));
        app.background_operation.as_mut().unwrap().kind = kind;
        app.handle_key_event(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        app.execute_action(ActionId::ZipCreate);
        app.execute_action(ActionId::ZipExtract);
        assert!(!app.should_quit);
        assert_eq!(app.overlay, OverlayMode::None);
        for (width, height) in [(80, 24), (18, 6)] {
            app.update_viewport_size(width, height);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|f| crate::tui::draw(f, &app)).unwrap();
            let buffer = terminal.backend().buffer();
            let line: String = (0..width)
                .map(|x| buffer[(x, height - 1)].symbol())
                .collect();
            assert!(line.contains(kind.label().trim_end_matches('.')), "{line}");
        }
    }
}
