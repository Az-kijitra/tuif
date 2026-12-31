mod common;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuif::app::{AppState, FocusPane};

fn explorer_index(app: &mut AppState) -> usize {
    let index = app
        .external_apps
        .iter()
        .position(|entry| entry.name == "Open Explorer")
        .unwrap();
    // Capture the real hotkey's launch request instead of opening GUI windows
    // in the test runner. Target selection and argument expansion are shared.
    app.external_apps[index].is_gui = false;
    index
}

fn open_explorer(app: &mut AppState) {
    app.handle_key_event(KeyEvent::new(
        KeyCode::Char('e'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    ));
}

#[test]
fn explorer_hotkey_opens_current_folder_regardless_of_focused_item_or_pane() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("日本語 folder, with spaces");
    std::fs::create_dir(&folder).unwrap();
    let file = root.path().join("sample.txt");
    std::fs::write(&file, "hello").unwrap();
    let mut app = common::fresh_app(root.path());
    explorer_index(&mut app);

    for item in ["sample.txt", "日本語 folder, with spaces"] {
        common::focus(&mut app, item);
        open_explorer(&mut app);
        let launch = app.pending_launch.take().unwrap();
        assert_eq!(launch.args, [root.path().to_string_lossy().as_ref()]);
        assert_eq!(launch.working_dir, root.path());
    }

    app.focus_pane = FocusPane::Tree;
    app.tree_cursor = app
        .tree_nodes
        .iter()
        .position(|node| node.path == folder)
        .unwrap();
    open_explorer(&mut app);
    let launch = app.pending_launch.take().unwrap();
    assert_eq!(launch.args, [root.path().to_string_lossy().as_ref()]);
    assert_eq!(launch.working_dir, root.path());
}

#[test]
fn explorer_hotkey_follows_navigation_into_an_empty_folder() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("日本語 folder, with spaces");
    std::fs::create_dir(&folder).unwrap();
    let mut app = common::fresh_app(root.path());
    explorer_index(&mut app);
    app.navigate_to(folder.clone());
    open_explorer(&mut app);
    let launch = app.pending_launch.take().unwrap();
    assert_eq!(launch.args, [folder.to_string_lossy().as_ref()]);
    assert_eq!(launch.working_dir, folder);
}

#[test]
fn explorer_does_not_open_a_stale_local_folder_when_browsing_sftp() {
    let root = tempfile::tempdir().unwrap();
    let mut app = common::fresh_app(root.path());
    explorer_index(&mut app);
    app.remote_dir = Some("/remote/folder".to_string());
    open_explorer(&mut app);
    assert!(app.pending_launch.is_none());
    assert!(app.status_message.contains("local folder"));
}

#[test]
fn custom_explorer_actions_keep_their_selected_item_target() {
    let root = tempfile::tempdir().unwrap();
    let selected = root.path().join("selected folder");
    std::fs::create_dir(&selected).unwrap();
    let mut app = common::fresh_app(root.path());
    let index = explorer_index(&mut app);
    app.external_apps[index].name = "Custom Explorer".to_string();
    open_explorer(&mut app);
    let launch = app.pending_launch.take().unwrap();
    assert_eq!(launch.args, [selected.to_string_lossy().as_ref()]);
    assert_eq!(launch.working_dir, selected);
}
