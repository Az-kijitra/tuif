//! Dragging the adjacent borders between the tree and the file list.

use ratatui::layout::Rect;

use super::*;

impl AppState {
    pub(super) fn handle_tree_resize(
        &mut self,
        ev: MouseEvent,
        tree: Option<Rect>,
        files: Rect,
    ) -> bool {
        let Some(tree) = tree.filter(|tree| tree.width >= 2 && files.width >= 2) else {
            self.cancel_tree_resize();
            return false;
        };

        if self.tree_resize_origin.is_some() {
            match ev.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    self.resize_tree_to_column(ev.column);
                }
                MouseEventKind::Up(MouseButton::Left) | MouseEventKind::Moved => {
                    // Moved also finishes a drag if the release happened outside
                    // the terminal and the terminal did not send an Up event.
                    self.resize_tree_to_column(ev.column);
                    self.finish_tree_resize();
                }
                MouseEventKind::Down(_) => self.cancel_tree_resize(),
                _ => {}
            }
            return true;
        }

        if ev.kind == MouseEventKind::Down(MouseButton::Left)
            && ev.row >= tree.y
            && ev.row < tree.bottom()
            && (ev.column == tree.right() - 1 || ev.column == files.x)
        {
            self.tree_resize_origin = Some((ev.column, self.layout.tree_width_percent));
            self.last_click = None;
            self.status_message = "Drag tree border to resize; Esc:Cancel".to_string();
            return true;
        }
        false
    }

    fn resize_tree_to_column(&mut self, column: u16) {
        let Some((start_column, start_width)) = self.tree_resize_origin else {
            return;
        };
        // Measure relative to the original grab point so either of the two
        // adjacent border cells can be grabbed without a jump on mouse-down.
        let delta =
            (i32::from(column) - i32::from(start_column)) * 100 / i32::from(self.term_width.max(1));
        self.layout.tree_width_percent = (i32::from(start_width) + delta).clamp(10, 50) as u16;
        self.status_message = format!(
            "Tree width: {}% (release to save; Esc:Cancel)",
            self.layout.tree_width_percent
        );
    }

    fn finish_tree_resize(&mut self) {
        let Some((_, start_width)) = self.tree_resize_origin.take() else {
            return;
        };
        let width = self.layout.tree_width_percent;
        self.status_message = format!("Tree width: {width}%");
        if width != start_width {
            self.ui_state.tree_width_percent = Some(width);
            // Save only once, on release, rather than writing on every motion.
            if let Err(error) = paths::ui_state_path()
                .and_then(|path| crate::config::ui_state::save(&path, &self.ui_state))
            {
                self.status_message = format!("Tree width: {width}% (save failed: {error})");
            }
        }
    }

    pub(in crate::app) fn cancel_tree_resize(&mut self) {
        if let Some((_, start_width)) = self.tree_resize_origin.take() {
            self.layout.tree_width_percent = start_width;
            self.status_message = "Tree resize cancelled".to_string();
        }
    }
}
