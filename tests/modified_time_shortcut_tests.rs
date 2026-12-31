//! The time toggle must have a key Windows Terminal forwards to the application.

mod common;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use tuif::{
    app::OverlayMode,
    config::config_toml::RawKeymapEntry,
    keymap::{ActionId, Keymap},
};

#[test]
fn ctrl_t_toggles_time_without_requesting_an_external_application() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("sample.txt"), "sample").unwrap();
    let mut app = common::fresh_app(root.path());
    assert_eq!(app.keymap.primary_label(ActionId::ToggleTime), "Ctrl+T");
    for enabled in [true, false] {
        app.handle_key_event(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!(app.ui_state.ui_show_time, enabled);
        assert!(app.pending_launch.is_none());
        assert!(app.pending_fuzzy.is_none());
        assert_eq!(app.overlay, OverlayMode::None);
        assert_eq!(
            app.status_message,
            if enabled {
                "Modified column: ON"
            } else {
                "Modified column: OFF"
            }
        );
    }
}

#[test]
fn legacy_key_is_only_an_alias_when_the_terminal_forwards_it() {
    let root = tempfile::tempdir().unwrap();
    let mut app = common::fresh_app(root.path());
    app.handle_key_event(KeyEvent::new(
        KeyCode::Char('T'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert!(app.ui_state.ui_show_time);
    assert!(app.pending_launch.is_none());
}

#[test]
fn powershell_shortcut_remains_separate_from_the_time_toggle() {
    let root = tempfile::tempdir().unwrap();
    let mut app = common::fresh_app(root.path());
    let shell = app
        .external_apps
        .iter_mut()
        .find(|a| a.name == "Open PowerShell")
        .unwrap();
    // Capture a launch request without requiring PowerShell on the test host.
    shell.program = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    shell.is_gui = false;
    app.handle_key_event(KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    ));
    let request = app.pending_launch.take().unwrap();
    assert_eq!(request.app_name, "Open PowerShell");
    assert!(!app.ui_state.ui_show_time);
}

#[test]
fn view_menu_shows_the_active_time_shortcut() {
    let root = tempfile::tempdir().unwrap();
    let mut app = common::fresh_app(root.path());
    for custom in [false, true] {
        if custom {
            app.keymap = Keymap::from_custom(&[RawKeymapEntry {
                action_id: "toggle_time".into(),
                value: Some("Alt+T".into()),
            }])
            .0;
        }
        app.overlay = OverlayMode::MenuBar {
            cat_idx: 2,
            item_idx: 3,
        };
        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        terminal.draw(|f| tuif::tui::draw(f, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        let text: String = (0..28)
            .flat_map(|y| (0..100).map(move |x| (x, y)))
            .map(|pos| buffer[pos].symbol())
            .collect();
        assert!(text.contains(if custom { "(Alt+T)" } else { "(Ctrl+T)" }));
        assert!(!text.contains("Ctrl+Shift+T"));
    }
}
