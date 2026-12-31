//! Keep drawing and hit testing inside the cells the terminal can actually display.

use std::io;

use ratatui::layout::Rect;
#[cfg(any(windows, test))]
use ratatui::layout::Size;

pub fn visible_area() -> io::Result<Rect> {
    let (width, height) = crossterm::terminal::size()?;
    let area = Rect::new(0, 0, width, height);

    #[cfg(windows)]
    if let Some(size) = windows::visible_size(area.as_size()) {
        return Ok(Rect::new(0, 0, size.width, size.height));
    }

    Ok(area)
}

#[cfg(any(windows, test))]
fn clamp_to_client(reported: Size, pixels: (i32, i32), cell: (i16, i16)) -> Size {
    if reported.width == 0
        || reported.height == 0
        || pixels.0 <= 0
        || pixels.1 <= 0
        || cell.0 <= 0
        || cell.1 <= 0
    {
        return reported;
    }

    // A partially visible row cannot hold a readable status line. Never enlarge
    // the backend's dimensions, and retain a cell when a window is very small.
    Size::new(
        (pixels.0 / i32::from(cell.0)).clamp(1, i32::from(reported.width)) as u16,
        (pixels.1 / i32::from(cell.1)).clamp(1, i32::from(reported.height)) as u16,
    )
}

#[cfg(windows)]
mod windows {
    use std::fs::File;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::System::Console::{
        GetConsoleWindow, GetCurrentConsoleFont, CONSOLE_FONT_INFO,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindowVisible};

    use super::{clamp_to_client, Size};

    pub(super) fn visible_size(reported: Size) -> Option<Size> {
        // Windows Terminal / ConPTY exposes a hidden console window. Its pixel
        // geometry is unrelated to the terminal pane; keep its reported grid.
        // SAFETY: These calls only inspect our process's console window.
        let window = unsafe { GetConsoleWindow() };
        if window.is_null() || unsafe { IsWindowVisible(window) } == 0 {
            return None;
        }

        // CONOUT$ follows the active (alternate) screen buffer. File owns and
        // closes the handle even when one of the following queries fails.
        let output = File::open("CONOUT$").ok()?;
        let mut client = RECT::default();
        let mut font = CONSOLE_FONT_INFO::default();
        // SAFETY: The handle is owned by output, the window was checked above,
        // and both output structures are valid for the duration of these calls.
        if unsafe { GetClientRect(window, &mut client) } == 0
            || unsafe { GetCurrentConsoleFont(output.as_raw_handle(), 0, &mut font) } == 0
        {
            return None;
        }

        Some(clamp_to_client(
            reported,
            (client.right - client.left, client.bottom - client.top),
            (font.dwFontSize.X, font.dwFontSize.Y),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_rows_clipped_by_the_console_client_area() {
        // Reproduced on conhost: the buffer reports 30 rows but the 463 px
        // client area only fits 28 complete rows of the 16 px console font.
        assert_eq!(
            clamp_to_client(Size::new(120, 30), (960, 463), (8, 16)),
            Size::new(120, 28)
        );
    }

    #[test]
    fn follows_resize_and_never_exceeds_the_reported_grid() {
        assert_eq!(
            clamp_to_client(Size::new(120, 30), (640, 320), (8, 16)),
            Size::new(80, 20)
        );
        assert_eq!(
            clamp_to_client(Size::new(80, 24), (1920, 1080), (8, 16)),
            Size::new(80, 24)
        );
    }

    #[test]
    fn unavailable_geometry_keeps_the_reported_grid() {
        let reported = Size::new(120, 30);
        for (pixels, cell) in [((0, 0), (8, 16)), ((960, 463), (0, 0))] {
            assert_eq!(clamp_to_client(reported, pixels, cell), reported);
        }
        assert_eq!(clamp_to_client(reported, (1, 1), (8, 16)), Size::new(1, 1));
        assert_eq!(
            clamp_to_client(Size::new(0, 0), (960, 463), (8, 16)),
            Size::new(0, 0)
        );
    }
}
