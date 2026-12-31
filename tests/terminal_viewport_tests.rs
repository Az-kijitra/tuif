//! The status bar must stay in the last fully visible row after a resize.

mod common;

use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::{Terminal, TerminalOptions, Viewport};

#[test]
fn status_bar_follows_the_visible_viewport_instead_of_the_larger_buffer() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("日本語.txt"), "内容").unwrap();
    let mut app = common::fresh_app(root.path());
    app.status_message = "STATUS VISIBLE".to_string();
    let mut terminal = Terminal::with_options(
        TestBackend::new(120, 30),
        TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 120, 28)),
        },
    )
    .unwrap();

    for (width, height, search) in [(120, 28, ""), (80, 20, "日本"), (120, 28, "")] {
        terminal.resize(Rect::new(0, 0, width, height)).unwrap();
        app.search_query = search.to_string();
        app.update_viewport_size(width, height);
        terminal.draw(|frame| tuif::tui::draw(frame, &app)).unwrap();

        let buffer = terminal.backend().buffer();
        let status: String = (0..width)
            .map(|x| buffer[(x, height - 1)].symbol())
            .collect();
        assert!(status.contains("STATUS VISIBLE"), "{status:?}");
        assert!(status.contains("Items: 1"));
        assert_eq!((app.term_width, app.term_height), (width, height));
    }
}
