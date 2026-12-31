mod common;

use std::sync::Mutex;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{backend::TestBackend, layout::Rect, Terminal};
use tuif::app::{AppState, FocusPane, OverlayMode};
use tuif::tui;

// These cases exercise persistence in the process's isolated config directory.
static CONFIG_LOCK: Mutex<()> = Mutex::new(());

fn app_in(root: &std::path::Path) -> AppState {
    let mut app = common::fresh_app(root);
    app.layout.tree_width_percent = 24;
    app.update_viewport_size(100, 28);
    app
}

fn mouse(app: &mut AppState, kind: MouseEventKind, column: u16, row: u16) {
    app.handle_mouse_event(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn boundary(app: &AppState) -> (u16, u16) {
    let (_, tree, _) = tui::main_panes_geometry(
        Rect::new(0, 0, app.term_width, app.term_height),
        !app.search_query.is_empty(),
        app.ui_state.ui_show_tree,
        app.layout.tree_width_percent,
    );
    let tree = tree.unwrap();
    (tree.right() - 1, tree.y + 2)
}

const PRESS: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
const DRAG: MouseEventKind = MouseEventKind::Drag(MouseButton::Left);
const RELEASE: MouseEventKind = MouseEventKind::Up(MouseButton::Left);

#[test]
fn dragging_either_border_resizes_without_selecting_or_opening_entries() {
    let _guard = CONFIG_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.txt"), "a").unwrap();
    std::fs::write(root.path().join("b.txt"), "b").unwrap();
    for border_offset in [0, 1] {
        let mut app = app_in(root.path());
        app.selected_paths.insert(root.path().join("a.txt"));
        let tree_cursor = app.tree_cursor;
        let (column, row) = boundary(&app);
        let column = column + border_offset;
        mouse(&mut app, PRESS, column, row);
        mouse(&mut app, DRAG, column + 11, row);
        assert_eq!(app.layout.tree_width_percent, 35);
        mouse(&mut app, RELEASE, column + 11, row);
        assert_eq!(app.current_dir, root.path());
        assert_eq!(app.focus_pane, FocusPane::FileList);
        assert_eq!(app.tree_cursor, tree_cursor);
        assert_eq!(app.selected_paths.len(), 1);
        assert_eq!(app.overlay, OverlayMode::None);

        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        terminal.draw(|frame| tui::draw(frame, &app)).unwrap();
        assert_eq!(terminal.backend().buffer()[(35, row)].symbol(), "│");
        mouse(&mut app, PRESS, 37, 4);
        assert_eq!(app.focused_entry().unwrap().name, "b.txt");
    }
}

#[test]
fn resize_is_clamped_and_stops_when_the_mouse_button_is_released() {
    let _guard = CONFIG_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let root = tempfile::tempdir().unwrap();
    let mut app = app_in(root.path());
    let (column, row) = boundary(&app);
    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, DRAG, u16::MAX, 0);
    assert_eq!(app.layout.tree_width_percent, 50);
    mouse(&mut app, DRAG, 0, 27);
    assert_eq!(app.layout.tree_width_percent, 10);
    mouse(&mut app, RELEASE, 0, 27);
    mouse(&mut app, DRAG, 70, row);
    assert_eq!(app.layout.tree_width_percent, 10);
}

#[test]
fn escape_and_terminal_resize_cancel_an_unfinished_drag() {
    let _guard = CONFIG_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let root = tempfile::tempdir().unwrap();
    let mut app = app_in(root.path());
    let (column, row) = boundary(&app);
    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, DRAG, column + 15, row);
    assert_eq!(app.layout.tree_width_percent, 39);
    app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.layout.tree_width_percent, 24);
    mouse(&mut app, RELEASE, column + 15, row);
    assert_eq!(app.layout.tree_width_percent, 24);

    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, DRAG, column + 15, row);
    app.update_viewport_size(120, 32);
    assert_eq!(app.layout.tree_width_percent, 24);
}

#[test]
fn hidden_tree_overlays_and_unstarted_drags_do_not_resize() {
    let _guard = CONFIG_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let root = tempfile::tempdir().unwrap();
    let mut app = app_in(root.path());
    let (column, row) = boundary(&app);
    mouse(&mut app, DRAG, column + 15, row);
    assert_eq!(app.layout.tree_width_percent, 24);

    app.ui_state.ui_show_tree = false;
    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, DRAG, column + 15, row);
    assert_eq!(app.layout.tree_width_percent, 24);

    app.ui_state.ui_show_tree = true;
    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, DRAG, column + 15, row);
    app.overlay = OverlayMode::SortMenu { cursor: 0 };
    mouse(&mut app, DRAG, column + 20, row);
    assert_eq!(app.layout.tree_width_percent, 24);

    app.overlay = OverlayMode::None;
    for width in [0, 1, 2, 3] {
        app.update_viewport_size(width, 0);
        mouse(&mut app, PRESS, 0, 0);
        mouse(&mut app, DRAG, 0, 0);
        assert_eq!(app.layout.tree_width_percent, 24);
    }
}

#[test]
fn width_is_saved_only_on_release_and_restored_without_rewriting_config() {
    let _guard = CONFIG_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let root = tempfile::tempdir().unwrap();
    let config_dir = common::isolate_config();
    let config_path = config_dir.join("config.toml");
    let config_text = "# Keep user comments\n[layout]\ntree_width_percent = 31\n";
    std::fs::write(&config_path, config_text).unwrap();
    let state_path = config_dir.join("ui-state.toml");
    tuif::config::ui_state::save(&state_path, &Default::default()).unwrap();

    let mut app = AppState::new(root.path().to_path_buf());
    assert_eq!(app.layout.tree_width_percent, 31);
    app.update_viewport_size(100, 28);
    let (column, row) = boundary(&app);
    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, DRAG, column + 9, row);
    assert_eq!(app.layout.tree_width_percent, 40);
    assert_eq!(
        tuif::config::ui_state::load(&state_path)
            .unwrap()
            .data
            .tree_width_percent,
        None,
        "drag motion must not write preferences"
    );
    mouse(&mut app, RELEASE, column + 9, row);
    assert_eq!(
        tuif::config::ui_state::load(&state_path)
            .unwrap()
            .data
            .tree_width_percent,
        Some(40)
    );
    let restored = AppState::new(root.path().to_path_buf());
    assert_eq!(restored.layout.tree_width_percent, 40);
    assert_eq!(std::fs::read_to_string(config_path).unwrap(), config_text);

    let before_click = std::fs::read(&state_path).unwrap();
    let (column, row) = boundary(&app);
    mouse(&mut app, PRESS, column, row);
    mouse(&mut app, RELEASE, column, row);
    assert_eq!(std::fs::read(state_path).unwrap(), before_click);
}
