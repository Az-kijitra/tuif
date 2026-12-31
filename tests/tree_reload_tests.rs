//! A reload shares one local snapshot while preserving tree refresh semantics.

mod common;

use std::{fs, path::Path};

use common::fresh_app;
use tuif::{
    app::{normalize_tree_key, AppState, FocusPane},
    keymap::ActionId,
};

fn children(app: &AppState, root: &Path) -> Vec<String> {
    app.tree_nodes
        .iter()
        .filter(|n| n.remote.is_none() && n.path.parent() == Some(root))
        .map(|n| n.name.clone())
        .collect()
}

#[test]
fn tree_order_is_independent_of_file_sort_and_search() {
    let root = tempfile::tempdir().unwrap();
    for name in ["dir10", "dir2", "Apple", "zeta", ".secret"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    fs::write(root.path().join("ordinary.txt"), "x").unwrap();
    let mut app = fresh_app(root.path());
    for key in ["name", "type", "size", "modified"] {
        for order in ["asc", "desc"] {
            for natural in [false, true] {
                app.ui_state.sort_key = key.into();
                app.ui_state.sort_order = order.into();
                app.general.natural_sort = natural;
                app.search_query = "ordinary".into();
                app.reload_dir();
                assert_eq!(
                    children(&app, root.path()),
                    ["Apple", "dir10", "dir2", "zeta"]
                );
                assert_eq!(app.visible_indices.len(), 1);
            }
        }
    }
    app.ui_state.ui_show_hidden = true;
    app.reload_dir();
    assert_eq!(
        children(&app, root.path()),
        [".secret", "Apple", "dir10", "dir2", "zeta"]
    );
    app.ui_state.ui_show_hidden = false;
    app.reload_dir();
    assert!(!children(&app, root.path()).contains(&".secret".to_string()));
}

#[test]
fn reload_refreshes_current_and_other_expanded_directories() {
    let root = tempfile::tempdir().unwrap();
    let sibling = root.path().join("sibling");
    let current = root.path().join("current");
    fs::create_dir_all(sibling.join("old")).unwrap();
    fs::create_dir_all(current.join("old")).unwrap();
    let mut app = fresh_app(&current);
    app.expanded_dirs.insert(normalize_tree_key(&sibling));
    app.rebuild_tree();
    assert_eq!(children(&app, &sibling), ["old"]);
    for parent in [&current, &sibling] {
        fs::remove_dir(parent.join("old")).unwrap();
        fs::create_dir(parent.join("new")).unwrap();
    }
    app.reload_dir();
    assert_eq!(children(&app, &current), ["new"]);
    assert_eq!(children(&app, &sibling), ["new"]);
}

#[test]
fn reexpanding_current_directory_observes_external_changes() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("old")).unwrap();
    let mut app = fresh_app(root.path());
    app.sync_tree_cursor_to_current_dir();
    app.focus_pane = FocusPane::Tree;
    app.execute_action(ActionId::MoveLeft);
    fs::create_dir(root.path().join("new")).unwrap();
    app.execute_action(ActionId::MoveRight);
    assert_eq!(children(&app, root.path()), ["new", "old"]);
}

#[test]
fn hidden_ancestor_remains_visible_and_removed_current_folder_falls_back() {
    let root = tempfile::tempdir().unwrap();
    let hidden = root.path().join(".hidden");
    let current = hidden.join("current");
    fs::create_dir_all(&current).unwrap();
    let mut app = fresh_app(&current);
    assert!(!app.ui_state.ui_show_hidden);
    assert!(children(&app, root.path()).contains(&".hidden".to_string()));
    fs::remove_dir(&current).unwrap();
    fs::create_dir(hidden.join("replacement")).unwrap();
    app.reload_dir();
    assert_eq!(app.current_dir, hidden);
    assert_eq!(children(&app, &hidden), ["replacement"]);
    assert_eq!(app.entries[0].name, "replacement");
}

#[test]
fn failed_listing_discards_previous_children() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("old")).unwrap();
    let mut app = fresh_app(root.path());
    let file = root.path().join("not-a-directory");
    fs::write(&file, "x").unwrap();
    let key = normalize_tree_key(&file);
    app.tree_children_cache
        .insert(key.clone(), vec![("stale".into(), file.join("stale"))]);
    app.current_dir = file;
    app.reload_dir();
    assert!(app.entries.is_empty());
    assert!(app.status_message.starts_with("Cannot read folder:"));
    assert!(!app.tree_children_cache.contains_key(&key));
}
