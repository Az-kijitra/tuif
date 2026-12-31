//! Built-in fullscreen image viewer overlay powered by `chafa.exe` (`sixels` / `symbols`).

use ratatui::layout::Rect;

use super::*;
use crate::viewer::image::{
    render_image_with_chafa, resolve_effective_format, ImageRenderFormat, RenderedImage,
};

impl AppState {
    /// Computes the inner image rectangle inside the fullscreen `ImageViewer` layout.
    pub fn image_viewport_inner(width: u16, height: u16) -> Rect {
        Rect {
            x: 1,
            y: 1,
            width: width.saturating_sub(2).max(1),
            height: height.saturating_sub(3).max(1),
        }
    }

    /// Opens a local image file in the built-in `ImageViewer` overlay and starts async `chafa` rendering.
    pub(in crate::app) fn open_image_viewer(&mut self, path: &Path) {
        let Some(format) = resolve_effective_format(self.viewer.image_protocol) else {
            self.status_message =
                "Image preview is disabled in config.toml ([viewer] image_protocol = \"off\")"
                    .to_string();
            return;
        };
        self.start_image_render(path.to_path_buf(), format);
    }

    fn start_image_render(&mut self, path: PathBuf, format: ImageRenderFormat) {
        if let Some(old_cancel) = self.image_render_cancel.take() {
            old_cancel.store(true, Ordering::Relaxed);
        }
        if self.sixel_painted.is_some() {
            self.sixel_needs_clear = true;
            self.sixel_painted = None;
        }

        self.image_render_gen = self.image_render_gen.wrapping_add(1);
        let generation = self.image_render_gen;
        let inner = Self::image_viewport_inner(self.term_width, self.term_height);
        let cols = inner.width;
        let rows = inner.height;
        let title = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Image")
            .to_string();
        let initial_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

        self.overlay = OverlayMode::ImageViewer {
            path: path.clone(),
            title,
            format,
            file_size: initial_size,
            rendered: None,
            error: None,
            render_cols: cols,
            render_rows: rows,
            generation,
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let bg_cancel = Arc::clone(&cancel_flag);
        let cfg = self.viewer.clone();
        let (tx, rx) = mpsc::channel();
        self.image_render_cancel = Some(cancel_flag);
        self.image_render_rx = Some(rx);

        std::thread::spawn(move || {
            let result = render_image_with_chafa(&path, cols, rows, format, &cfg, &bg_cancel);
            let _ = tx.send(ImageRenderDone {
                generation,
                cols,
                rows,
                format,
                result,
            });
        });
    }

    /// Polls async `chafa` results and re-renders automatically when the terminal resizes.
    pub fn poll_image_render(&mut self) {
        if let Some(rx) = &self.image_render_rx {
            if let Ok(done) = rx.try_recv() {
                self.image_render_rx = None;
                self.image_render_cancel = None;
                if let OverlayMode::ImageViewer {
                    ref mut rendered,
                    ref mut error,
                    ref mut file_size,
                    generation,
                    ..
                } = self.overlay
                {
                    if generation == done.generation {
                        match done.result {
                            Ok((img, sz)) => {
                                *file_size = sz;
                                *rendered = Some(img);
                                *error = None;
                            }
                            Err(msg) => {
                                *rendered = None;
                                *error = Some(msg);
                            }
                        }
                    }
                }
            }
        }

        // If the terminal resized while viewing an image, re-render to fit the new viewport.
        let resize_target = if let OverlayMode::ImageViewer {
            ref path,
            format,
            render_cols,
            render_rows,
            ..
        } = self.overlay
        {
            let inner = Self::image_viewport_inner(self.term_width, self.term_height);
            if inner.width != render_cols || inner.height != render_rows {
                Some((path.clone(), format))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((path, format)) = resize_target {
            self.start_image_render(path, format);
        }
    }

    pub fn close_image_viewer(&mut self) {
        if let Some(cancel) = self.image_render_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.image_render_rx = None;
        if self.sixel_painted.is_some()
            || matches!(
                self.overlay,
                OverlayMode::ImageViewer {
                    format: ImageRenderFormat::Sixels,
                    ..
                }
            )
        {
            self.sixel_needs_clear = true;
            self.sixel_painted = None;
        }
        self.overlay = OverlayMode::None;
    }

    pub(super) fn overlay_key_image_viewer(&mut self, ev: KeyEvent) {
        let OverlayMode::ImageViewer { path, format, .. } = self.overlay.clone() else {
            return;
        };
        match ev.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_image_viewer(),
            KeyCode::Char('m') => {
                self.start_image_render(path, format.toggle());
            }
            KeyCode::Char('o') => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                match crate::external_apps::open_with_default_app(&path) {
                    Ok(()) => {
                        self.status_message = format!("Opened with Windows default app: {name}");
                    }
                    Err(e) => self.status_message = e,
                }
            }
            _ => {}
        }
    }

    /// Returns `true` once when the main loop must call `terminal.clear()` to erase Sixel graphics.
    pub fn take_sixel_needs_clear(&mut self) -> bool {
        let flag = self.sixel_needs_clear;
        self.sixel_needs_clear = false;
        flag
    }

    /// Returns `(inner_rect, generation, sixel_bytes)` when a Sixel image is ready and not yet painted.
    pub fn pending_sixel_to_paint(&self, viewport: Rect) -> Option<(Rect, u64, &[u8])> {
        let OverlayMode::ImageViewer {
            rendered: Some(RenderedImage::Sixels(ref bytes)),
            generation,
            ..
        } = self.overlay
        else {
            return None;
        };
        let inner = Self::image_viewport_inner(viewport.width, viewport.height);
        if self.sixel_painted == Some((inner, generation)) {
            return None;
        }
        Some((inner, generation, bytes.as_slice()))
    }

    pub fn mark_sixel_painted(&mut self, inner: Rect, generation: u64) {
        self.sixel_painted = Some((inner, generation));
    }
}
