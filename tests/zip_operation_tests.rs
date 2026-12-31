//! ZIP prompts start background work while preserving archive validation and UI state.

mod common;

use std::{
    fs,
    io::{Read, Write},
};

use common::{focus, fresh_app, key, type_text, wait_for_operation};
use crossterm::event::KeyCode;
use tuif::{
    app::{normalize_tree_key, AppState, FocusPane, OverlayMode},
    keymap::ActionId,
};

fn submit(app: &mut AppState, value: &str) {
    let len = match &app.overlay {
        OverlayMode::Input { buffer, .. } => buffer.chars().count(),
        other => panic!("expected ZIP prompt, got {other:?}"),
    };
    for _ in 0..len {
        app.handle_key_event(key(KeyCode::Backspace));
    }
    type_text(app, value);
    app.handle_key_event(key(KeyCode::Enter));
    assert!(
        app.is_operation_running(),
        "ZIP must return before polling completion"
    );
    assert_eq!(app.overlay, OverlayMode::None);
    wait_for_operation(app);
    assert_eq!(app.background_status(), None);
}

#[test]
fn selected_files_round_trip_and_selection_is_kept() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "alpha").unwrap();
    fs::write(root.path().join("日本語.txt"), "日本語の内容").unwrap();
    fs::write(root.path().join("unselected.txt"), "untouched").unwrap();
    let mut app = fresh_app(root.path());
    let selected = [root.path().join("a.txt"), root.path().join("日本語.txt")];
    app.selected_paths.extend(selected.iter().cloned());
    app.execute_action(ActionId::ZipCreate);
    submit(&mut app, "bundle.zip");
    assert!(
        app.status_message.starts_with("Created ZIP (2 entries):"),
        "{}",
        app.status_message
    );
    assert!(selected.iter().all(|p| app.selected_paths.contains(p)));
    let mut archive =
        zip::ZipArchive::new(fs::File::open(root.path().join("bundle.zip")).unwrap()).unwrap();
    assert_eq!(archive.len(), 2);
    let mut contents = String::new();
    archive
        .by_name("日本語.txt")
        .unwrap()
        .read_to_string(&mut contents)
        .unwrap();
    assert_eq!(contents, "日本語の内容");
    drop(archive);
    focus(&mut app, "bundle.zip");
    app.execute_action(ActionId::ZipExtract);
    submit(&mut app, "restored");
    assert!(
        app.status_message.starts_with("Extracted ZIP (2 files):"),
        "{}",
        app.status_message
    );
    assert_eq!(
        fs::read_to_string(root.path().join("restored/a.txt")).unwrap(),
        "alpha"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("restored/日本語.txt")).unwrap(),
        "日本語の内容"
    );
    assert!(!root.path().join("restored/unselected.txt").exists());
    assert!(selected.iter().all(|p| app.selected_paths.contains(p)));
    assert!(app.entries.iter().any(|e| e.name == "restored"));
}

#[test]
fn tree_compression_uses_targets_parent_as_base_directory() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("source")).unwrap();
    fs::create_dir(root.path().join("other")).unwrap();
    fs::write(root.path().join("source/data.txt"), "data").unwrap();
    let mut app = fresh_app(&root.path().join("other"));
    let key = normalize_tree_key(&root.path().join("source"));
    app.tree_cursor = app
        .tree_nodes
        .iter()
        .position(|n| normalize_tree_key(&n.path) == key)
        .unwrap();
    app.focus_pane = FocusPane::Tree;
    app.execute_action(ActionId::ZipCreate);
    submit(&mut app, "tree.zip");
    assert!(
        app.status_message.starts_with("Created ZIP"),
        "{}",
        app.status_message
    );
    assert!(root.path().join("tree.zip").is_file());
    assert!(!root.path().join("other/tree.zip").exists());
    let mut archive =
        zip::ZipArchive::new(fs::File::open(root.path().join("tree.zip")).unwrap()).unwrap();
    assert!(archive.by_name("source/data.txt").is_ok());
}

#[test]
fn compression_validation_error_unlocks_ui_and_allows_retry() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("source")).unwrap();
    fs::write(root.path().join("source/data.txt"), "keep").unwrap();
    let mut app = fresh_app(root.path());
    focus(&mut app, "source");
    app.execute_action(ActionId::ZipCreate);
    submit(&mut app, "source/inside.zip");
    assert!(app.status_message.starts_with("ZIP compression error:"));
    assert!(!root.path().join("source/inside.zip").exists());
    assert_eq!(
        fs::read_to_string(root.path().join("source/data.txt")).unwrap(),
        "keep"
    );
    app.execute_action(ActionId::ZipCreate);
    submit(&mut app, "outside.zip");
    assert!(root.path().join("outside.zip").exists());
    app.handle_key_event(key(KeyCode::Char('q')));
    assert!(app.should_quit);
}

#[test]
fn corrupt_zip_error_keeps_sources_and_restores_input() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("bad.zip"), "not a zip").unwrap();
    let mut app = fresh_app(root.path());
    app.execute_action(ActionId::ZipExtract);
    submit(&mut app, "output");
    assert!(app.status_message.starts_with("ZIP extraction error:"));
    assert_eq!(
        fs::read_to_string(root.path().join("bad.zip")).unwrap(),
        "not a zip"
    );
    assert!(!root.path().join("output").exists());
    app.handle_key_event(key(KeyCode::Char('/')));
    assert!(matches!(app.overlay, OverlayMode::Input { .. }));
    app.handle_key_event(key(KeyCode::Esc));
    app.handle_key_event(key(KeyCode::Char('q')));
    assert!(app.should_quit);
}

#[test]
fn zip_prompts_can_be_cancelled_before_start() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("sample.zip"), "placeholder").unwrap();
    let mut app = fresh_app(root.path());
    for action in [ActionId::ZipCreate, ActionId::ZipExtract] {
        app.execute_action(action);
        assert!(matches!(app.overlay, OverlayMode::Input { .. }));
        app.handle_key_event(key(KeyCode::Esc));
        assert_eq!(app.overlay, OverlayMode::None);
        assert!(!app.is_operation_running());
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn extraction_conflict_does_not_overwrite_existing_file() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = zip::ZipWriter::new(fs::File::create(root.path().join("sample.zip")).unwrap());
    writer
        .start_file("data.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"archive data").unwrap();
    writer.finish().unwrap();
    fs::create_dir(root.path().join("output")).unwrap();
    fs::write(root.path().join("output/data.txt"), "keep existing").unwrap();
    let mut app = fresh_app(root.path());
    focus(&mut app, "sample.zip");
    app.execute_action(ActionId::ZipExtract);
    submit(&mut app, "output");
    assert!(app.status_message.starts_with("ZIP extraction error:"));
    assert_eq!(
        fs::read_to_string(root.path().join("output/data.txt")).unwrap(),
        "keep existing"
    );
    app.handle_key_event(key(KeyCode::Char('q')));
    assert!(app.should_quit);
}

#[test]
fn compression_never_silently_overwrites_an_existing_zip() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("input.txt"), "source").unwrap();
    fs::write(
        root.path().join("existing.zip"),
        "PRECIOUS EXISTING ARCHIVE",
    )
    .unwrap();
    let mut app = fresh_app(root.path());
    focus(&mut app, "input.txt");
    app.execute_action(ActionId::ZipCreate);
    submit(&mut app, "existing.zip");
    assert!(app.status_message.starts_with("ZIP compression error:"));
    assert_eq!(
        fs::read_to_string(root.path().join("existing.zip")).unwrap(),
        "PRECIOUS EXISTING ARCHIVE"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("input.txt")).unwrap(),
        "source"
    );
}
