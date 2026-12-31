//! Choice-only deletion dialog, shared by local and remote operations.

use super::*;

impl AppState {
    pub(super) fn request_delete(&mut self, request: DeleteRequest) {
        if self.general.confirm_delete {
            self.overlay = OverlayMode::ConfirmDelete {
                request,
                // Preserve the existing Enter-to-confirm shortcut.
                confirm_selected: true,
            };
        } else {
            self.execute_delete_request(request);
        }
    }

    fn execute_delete_request(&mut self, request: DeleteRequest) {
        self.overlay = OverlayMode::None;
        match request {
            DeleteRequest::Local { permanent, targets } => {
                self.start_local_delete(targets, permanent)
            }
            DeleteRequest::Remote { targets } => self.start_remote_delete(targets),
        }
    }

    pub(super) fn overlay_key_delete(
        &mut self,
        ev: KeyEvent,
        request: DeleteRequest,
        confirm_selected: bool,
    ) {
        if ev
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            return;
        }
        match ev.code {
            KeyCode::Esc | KeyCode::Char('n' | 'N') => self.overlay = OverlayMode::None,
            KeyCode::Char('y' | 'Y') => self.execute_delete_request(request),
            KeyCode::Enter if confirm_selected => self.execute_delete_request(request),
            KeyCode::Enter => self.overlay = OverlayMode::None,
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Tab
            | KeyCode::BackTab => {
                self.overlay = OverlayMode::ConfirmDelete {
                    request,
                    confirm_selected: !confirm_selected,
                };
            }
            _ => {}
        }
    }

    pub(super) fn overlay_mouse_delete(
        &mut self,
        ev: MouseEvent,
        area: ratatui::layout::Rect,
        request: DeleteRequest,
    ) {
        let Some(confirm) = crate::tui::delete_confirmation::button_at(area, ev.column, ev.row)
        else {
            return;
        };
        match ev.kind {
            MouseEventKind::Moved => {
                self.overlay = OverlayMode::ConfirmDelete {
                    request,
                    confirm_selected: confirm,
                };
            }
            MouseEventKind::Down(MouseButton::Left) if confirm => {
                self.execute_delete_request(request)
            }
            MouseEventKind::Down(MouseButton::Left) => self.overlay = OverlayMode::None,
            _ => {}
        }
    }
}
