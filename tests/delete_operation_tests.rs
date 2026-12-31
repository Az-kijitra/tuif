//! Real file operations through the same action and completion APIs as the UI.

mod common;

use std::fs;

use common::{fresh_app, key, wait_for_operation};
use crossterm::event::KeyCode;
use tuif::app::{DeleteRequest, InputPromptKind, OverlayMode};

#[test]
fn nested_delete_reports_partial_failure_and_input_resumes() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("nested");
    fs::create_dir_all(target.join("child")).unwrap();
    fs::write(target.join("child/file.txt"), "test").unwrap();
    fs::write(root.path().join("keep.txt"), "keep").unwrap();
    let mut app = fresh_app(root.path());
    app.overlay = OverlayMode::ConfirmDelete {
        request: DeleteRequest::Local {
            permanent: true,
            targets: vec![target.clone(), root.path().join("missing")],
        },
        confirm_selected: true,
    };
    app.handle_key_event(key(KeyCode::Enter));
    assert!(app.is_operation_running());
    assert_eq!(app.overlay, OverlayMode::None);
    wait_for_operation(&mut app);
    assert!(!target.exists());
    assert!(root.path().join("keep.txt").exists());
    assert!(app
        .status_message
        .starts_with("Delete complete: 1 succeeded / 1 failed"));
    assert!(app.status_message.contains("missing"));
    assert_eq!(app.visible_indices.len(), 1);
    app.handle_key_event(key(KeyCode::Char('/')));
    assert!(matches!(
        app.overlay,
        OverlayMode::Input {
            kind: InputPromptKind::Search,
            ..
        }
    ));
    app.handle_key_event(key(KeyCode::Esc));
    app.handle_key_event(key(KeyCode::Char('q')));
    assert!(app.should_quit);
}

#[test]
fn deleting_a_folder_from_files_removes_the_folder_itself() {
    for permanent in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("delete-folder");
        fs::create_dir_all(target.join("nested/empty")).unwrap();
        fs::write(target.join("top.txt"), "top").unwrap();
        fs::write(target.join("nested/child.txt"), "child").unwrap();
        fs::write(root.path().join("keep.txt"), "keep").unwrap();
        let mut app = fresh_app(root.path());
        app.general.confirm_delete = true;
        app.general.delete_to_trash = true;
        common::focus(&mut app, "delete-folder");
        app.handle_key_event(if permanent {
            common::key_mod(KeyCode::Delete, crossterm::event::KeyModifiers::SHIFT)
        } else {
            key(KeyCode::Delete)
        });
        assert!(matches!(&app.overlay, OverlayMode::ConfirmDelete {
            request: DeleteRequest::Local { targets, permanent: mode }, ..
        } if targets == std::slice::from_ref(&target) && *mode == permanent));
        app.handle_key_event(key(KeyCode::Enter));
        wait_for_operation(&mut app);
        assert!(
            !target.exists(),
            "folder remains (permanent={permanent}), {}",
            app.status_message
        );
        assert_eq!(
            app.status_message,
            "Delete complete: 1 succeeded / 0 failed"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("keep.txt")).unwrap(),
            "keep"
        );
        assert!(!common::visible_names(&app).contains(&"delete-folder".to_string()));
    }
}

#[cfg(windows)]
#[test]
fn folder_in_use_does_not_report_success_after_trashing_only_its_contents() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("in-use-folder");
    fs::create_dir(&target).unwrap();
    let child = target.join("must-stay.txt");
    fs::write(&child, "keep").unwrap();
    // Model another process holding the folder as its working directory.
    let _lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .custom_flags(0x02000000)
        .open(&target)
        .unwrap();
    let mut app = fresh_app(root.path());
    app.general.confirm_delete = true;
    app.general.delete_to_trash = true;
    common::focus(&mut app, "in-use-folder");
    app.handle_key_event(key(KeyCode::Delete));
    app.handle_key_event(key(KeyCode::Enter));
    wait_for_operation(&mut app);
    assert!(target.is_dir());
    assert!(
        child.exists(),
        "the folder is in use, so its contents must stay intact; {}",
        app.status_message
    );
    assert!(
        app.status_message.contains("0 succeeded / 1 failed"),
        "{}",
        app.status_message
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires the interactive user Recycle Bin; run explicitly outside the sandbox"]
fn trashed_folder_is_restorable_as_one_item_with_its_nested_contents() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("folder-restore-check");
    fs::create_dir_all(target.join("nested/empty")).unwrap();
    fs::write(target.join("日本語.txt"), "original contents").unwrap();
    fs::write(target.join("nested/child.txt"), "nested contents").unwrap();
    let mut app = fresh_app(root.path());
    app.general.confirm_delete = true;
    app.general.delete_to_trash = true;
    common::focus(&mut app, "folder-restore-check");
    app.handle_key_event(key(KeyCode::Delete));
    app.handle_key_event(key(KeyCode::Enter));
    wait_for_operation(&mut app);
    assert!(!target.exists(), "{}", app.status_message);
    // Limit restore to the exact generated path; never alter unrelated Bin items.
    let items: Vec<_> = trash::os_limited::list()
        .unwrap()
        .into_iter()
        .filter(|item| item.original_path() == target)
        .collect();
    assert_eq!(
        items.len(),
        1,
        "the whole folder must be one Recycle Bin item"
    );
    trash::os_limited::restore_all(items).unwrap();
    assert_eq!(
        fs::read_to_string(target.join("日本語.txt")).unwrap(),
        "original contents"
    );
    assert_eq!(
        fs::read_to_string(target.join("nested/child.txt")).unwrap(),
        "nested contents"
    );
    assert!(target.join("nested/empty").is_dir());
}
