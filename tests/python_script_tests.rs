mod common;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use tuif::app::OverlayMode;

#[test]
fn python_scripts_are_runnable_case_insensitively() {
    for name in ["script.py", "SCRIPT.PY", "日本語.py"] {
        assert!(tuif::external_apps::is_runnable_script(
            std::path::Path::new(name)
        ));
    }
    assert!(!tuif::external_apps::is_runnable_script(
        std::path::Path::new("script.py.txt")
    ));
}

#[test]
fn python_file_opens_the_existing_user_and_administrator_menu() {
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("setup.py");
    std::fs::write(&script, "print('hello')\n").unwrap();
    let mut app = common::fresh_app(root.path());
    app.handle_key_event(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    assert_eq!(
        app.overlay,
        OverlayMode::RunScriptMenu {
            path: script.clone(),
            cursor: 0,
        }
    );

    app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(
        app.overlay,
        OverlayMode::RunScriptMenu {
            path: script,
            cursor: 1,
        }
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
    terminal.draw(|frame| tuif::tui::draw(frame, &app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(text.contains("Run as User"));
    assert!(text.contains("Run as Administrator"));
    app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.overlay, OverlayMode::None);
    assert!(app.pending_launch.is_none());
}

#[test]
fn python_user_choice_queues_the_interpreter_and_script_directory() {
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("日本語.py");
    std::fs::write(&script, "print('hello')\n").unwrap();
    let mut app = common::fresh_app(root.path());
    app.handle_key_event(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    app.handle_key_event(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
    assert_eq!(app.overlay, OverlayMode::None);
    if let Some(launch) = app.pending_launch.take() {
        assert!(launch.exe.is_absolute());
        let name = launch.exe.file_name().unwrap().to_string_lossy();
        assert!(name.eq_ignore_ascii_case("python.exe") || name.eq_ignore_ascii_case("py.exe"));
        assert_eq!(launch.args.last().unwrap(), &script.to_string_lossy());
        assert_eq!(launch.working_dir, root.path());
        assert!(launch.pause_on_exit);
    } else {
        // CI environments without Python still exercise the user-visible error.
        assert!(app.status_message.contains("Python was not found"));
    }
}
