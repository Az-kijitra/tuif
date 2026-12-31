//! Deletion is a modal choice with visible buttons, never an editable text field.
mod common;

use common::{ctrl, fresh_app, key, wait_for_operation};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{backend::TestBackend, layout::Rect, Terminal};
use tuif::{
    app::{AppState, DeleteRequest, OverlayMode},
    keymap::ActionId,
    tui,
};

fn fixture() -> (tempfile::TempDir, AppState) {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("delete-me.txt"), "generated").unwrap();
    let mut app = fresh_app(root.path());
    app.general.confirm_delete = true;
    app.general.delete_to_trash = true;
    app.update_viewport_size(100, 28);
    (root, app)
}

fn render(app: &AppState, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| tui::draw(frame, app)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn trash_and_permanent_delete_show_target_warning_and_buttons_without_a_caret() {
    let (_root, mut app) = fixture();
    for (action, title, warning) in [
        (
            ActionId::Delete,
            "Move to Recycle Bin",
            "You can restore these items",
        ),
        (
            ActionId::DeletePermanent,
            "Permanent deletion",
            "This cannot be undone.",
        ),
    ] {
        app.overlay = OverlayMode::None;
        app.execute_action(action);
        let text = render(&app, 100, 28);
        for expected in [
            title,
            warning,
            "delete-me.txt",
            "[ Delete ]",
            "[ Cancel ]",
            "Enter: choose",
        ] {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        assert!(!text.contains('\u{2588}'));
    }
}

#[test]
fn tab_arrows_and_enter_can_cancel_and_text_is_not_editable() {
    let (root, mut app) = fixture();
    for select_cancel in [
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Up,
        KeyCode::Down,
    ] {
        app.execute_action(ActionId::DeletePermanent);
        let original = app.overlay.clone();
        app.handle_key_event(ctrl('y'));
        app.handle_key_event(key(KeyCode::Char('a')));
        app.handle_key_event(key(KeyCode::Backspace));
        assert_eq!(app.overlay, original);
        app.handle_key_event(key(select_cancel));
        assert!(matches!(
            app.overlay,
            OverlayMode::ConfirmDelete {
                confirm_selected: false,
                ..
            }
        ));
        app.handle_key_event(key(KeyCode::Enter));
        assert_eq!(app.overlay, OverlayMode::None);
        assert!(root.path().join("delete-me.txt").exists());
    }
}

#[test]
fn enter_on_default_button_and_y_preserve_confirmation_shortcuts() {
    for confirm in [KeyCode::Enter, KeyCode::Char('y'), KeyCode::Char('Y')] {
        let (root, mut app) = fixture();
        app.execute_action(ActionId::DeletePermanent);
        app.handle_key_event(key(confirm));
        wait_for_operation(&mut app);
        assert_eq!(
            app.status_message,
            "Delete complete: 1 succeeded / 0 failed"
        );
        assert!(!root.path().join("delete-me.txt").exists());
    }
}

fn mouse(app: &mut AppState, kind: MouseEventKind, x: u16, y: u16) {
    app.handle_mouse_event(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    });
}

#[test]
fn visible_buttons_accept_hover_and_click_and_outside_click_does_not_leak() {
    for confirm in [false, true] {
        let (root, mut app) = fixture();
        app.execute_action(ActionId::DeletePermanent);
        let original = app.overlay.clone();
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 0, 0);
        assert_eq!(app.overlay, original);
        let (x, y) = (0..28)
            .flat_map(|y| (0..100).map(move |x| (x, y)))
            .find(|&(x, y)| {
                tui::delete_confirmation::button_at(Rect::new(0, 0, 100, 28), x, y) == Some(confirm)
            })
            .unwrap();
        mouse(&mut app, MouseEventKind::Moved, x, y);
        assert!(
            matches!(app.overlay, OverlayMode::ConfirmDelete { confirm_selected, .. } if confirm_selected == confirm)
        );
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x, y);
        wait_for_operation(&mut app);
        assert_eq!(app.overlay, OverlayMode::None);
        assert_eq!(root.path().join("delete-me.txt").exists(), !confirm);
    }
}

#[test]
fn remote_delete_is_distinct_and_cancel_never_requires_a_connection() {
    let (_root, mut app) = fixture();
    app.overlay = OverlayMode::ConfirmDelete {
        request: DeleteRequest::Remote {
            targets: vec!["/remote/報告書.txt".into()],
        },
        confirm_selected: true,
    };
    let text = render(&app, 100, 28);
    assert!(text.contains("Remote deletion"));
    assert!(text.contains("Permanently delete 1 remote item(s)?"));
    assert!(text.contains("cannot be restored"));
    assert!(text.replace(' ', "").contains("報告書.txt"));
    app.handle_key_event(key(KeyCode::Esc));
    assert_eq!(app.overlay, OverlayMode::None);
    assert!(!app.is_operation_running());
}

#[test]
fn multiple_targets_and_narrow_terminals_render_with_bounded_hit_areas() {
    let (root, mut app) = fixture();
    app.overlay = OverlayMode::ConfirmDelete {
        request: DeleteRequest::Local {
            permanent: true,
            targets: (0..5)
                .map(|i| root.path().join(format!("長い名前の報告書-{i}.txt")))
                .collect(),
        },
        confirm_selected: true,
    };
    let text = render(&app, 100, 28);
    assert!(text.contains("5 item(s)?"));
    assert!(text.contains("... and 2 more"));
    for (width, height) in [(80, 24), (40, 12), (18, 6), (1, 1), (0, 0)] {
        render(&app, width, height);
        let area = Rect::new(7, 9, width, height);
        for x in 0..width + 10 {
            for y in 0..height + 12 {
                if tui::delete_confirmation::button_at(area, x, y).is_some() {
                    assert!(area.contains((x, y).into()));
                }
            }
        }
    }
}
