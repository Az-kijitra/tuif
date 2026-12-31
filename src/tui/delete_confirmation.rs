//! Bounded deletion dialog. Rendering and mouse input share the same geometry.

use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

use super::truncate_display_width;
use crate::{app::DeleteRequest, theme::Theme};

struct Geometry {
    popup: Rect,
    body: Rect,
    delete: Rect,
    cancel: Rect,
    hint: Rect,
}

fn geometry(area: Rect) -> Geometry {
    let width = area.width.saturating_sub(2).min(70);
    let height = area.height.min(11);
    let popup = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    let inner = Block::default().borders(Borders::ALL).inner(popup);
    let horizontal = inner.width >= 22;
    let hint_height = u16::from(horizontal && inner.height >= 7);
    let button_rows = if horizontal { 1 } else { 2 }.min(inner.height);
    let footer_height = (button_rows + hint_height * 2).min(inner.height);
    let y = inner.bottom().saturating_sub(footer_height);
    let button_width = inner.width.min(10);
    let x = if horizontal {
        inner.x + (inner.width - 22) / 2
    } else {
        inner.x
    };
    let delete = Rect::new(x, y, button_width, button_rows.min(1));
    let cancel = if horizontal {
        Rect::new(x + 12, y, button_width, button_rows.min(1))
    } else {
        Rect::new(
            x,
            y + button_rows.saturating_sub(1),
            button_width,
            u16::from(button_rows >= 2),
        )
    };
    Geometry {
        popup,
        body: Rect::new(inner.x, inner.y, inner.width, y.saturating_sub(inner.y)),
        delete,
        cancel,
        hint: Rect::new(
            inner.x,
            inner.bottom().saturating_sub(hint_height),
            inner.width,
            hint_height,
        ),
    }
}

/// `Some(true)` identifies Delete, `Some(false)` identifies Cancel.
pub fn button_at(area: Rect, x: u16, y: u16) -> Option<bool> {
    let layout = geometry(area);
    if layout.delete.contains((x, y).into()) {
        Some(true)
    } else if layout.cancel.contains((x, y).into()) {
        Some(false)
    } else {
        None
    }
}

pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    request: &DeleteRequest,
    confirm_selected: bool,
    theme: &Theme,
) {
    let (title, question, warning, names, permanent) = match request {
        DeleteRequest::Local { permanent, targets } => (
            if *permanent {
                " Permanent deletion "
            } else {
                " Move to Recycle Bin "
            },
            if *permanent {
                format!("Permanently delete {} item(s)?", targets.len())
            } else {
                format!("Move {} item(s) to Trash?", targets.len())
            },
            if *permanent {
                "This cannot be undone."
            } else {
                "You can restore these items from the Recycle Bin."
            },
            targets
                .iter()
                .take(3)
                .map(|p| {
                    p.file_name()
                        .unwrap_or(p.as_os_str())
                        .to_string_lossy()
                        .into_owned()
                })
                .collect::<Vec<_>>(),
            *permanent,
        ),
        DeleteRequest::Remote { targets } => (
            " Remote deletion ",
            format!("Permanently delete {} remote item(s)?", targets.len()),
            "Remote items cannot be restored from the Recycle Bin.",
            targets
                .iter()
                .take(3)
                .map(|p| crate::remote::path::file_name(p))
                .collect(),
            true,
        ),
    };
    let count = match request {
        DeleteRequest::Local { targets, .. } => targets.len(),
        DeleteRequest::Remote { targets } => targets.len(),
    };
    let layout = geometry(area);
    let base = Style::default().fg(theme.file).bg(theme.bg);
    let accent = if permanent { Color::Red } else { Color::Yellow };
    frame.render_widget(Clear, layout.popup);
    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .title(title)
            .style(base)
            .border_style(Style::default().fg(accent)),
        layout.popup,
    );
    let mut lines = vec![
        Line::styled(question, Style::default().add_modifier(Modifier::BOLD)),
        Line::styled(warning, Style::default().fg(accent)),
    ];
    for name in names {
        lines.push(Line::from(truncate_display_width(
            &format!("  {name}"),
            layout.body.width as usize,
        )));
    }
    if count > 3 {
        lines.push(Line::from(format!("  ... and {} more", count - 3)));
    }
    frame.render_widget(Paragraph::new(lines).style(base), layout.body);
    for (rect, text, selected) in [
        (layout.delete, "[ Delete ]", confirm_selected),
        (layout.cancel, "[ Cancel ]", !confirm_selected),
    ] {
        let style = if selected {
            base.fg(theme.cursor_fg)
                .bg(theme.cursor_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            base
        };
        frame.render_widget(
            Paragraph::new(text)
                .alignment(Alignment::Center)
                .style(style),
            rect,
        );
    }
    frame.render_widget(
        Paragraph::new("Tab/Arrows: select   Enter: choose   Esc: cancel")
            .alignment(Alignment::Center)
            .style(base),
        layout.hint,
    );
}
