//! Terminal image preview powered by external `chafa.exe` (`--format=sixels` and `--format=symbols`).
//!
//! - Supports `png`, `jpg`, `jpeg`, `bmp`, `gif`, `webp`, `ico`, `tif`, `tiff`, `svg`, `svgz`,
//!   `avif`, `heic`, `heif`.
//! - Uses `sixels` on Windows Terminal (`WT_SESSION` present) for photo-quality pixel graphics,
//!   or `symbols` (24-bit TrueColor Unicode blocks) as a universal Ratatui-native fallback.
//! - Streams stdout concurrently with a bounded timeout and cooperative cancellation so
//!   large images or fast live-preview scrolling never block or deadlock.

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::config::config_toml::{ImageProtocol, ViewerConfig};
use crate::external_apps::resolve_executable;
use crate::pane_ipc::wt::is_windows_terminal;
use crate::viewer::classify::extension_of;

const CHAFA_TIMEOUT: Duration = Duration::from_secs(5);

/// Image extensions supported by `tuif`'s `chafa`-backed image viewer.
pub const PREVIEWABLE_IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "gif", "webp", "ico", "tif", "tiff", "svg", "svgz", "avif",
    "heic", "heif",
];

/// Concrete `chafa` output format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageRenderFormat {
    /// Pixel-based Sixel graphics (`chafa --format=sixels`).
    Sixels,
    /// 24-bit TrueColor Unicode symbols (`chafa --format=symbols`).
    Symbols,
}

impl ImageRenderFormat {
    pub fn toggle(self) -> Self {
        match self {
            Self::Sixels => Self::Symbols,
            Self::Symbols => Self::Sixels,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sixels => "chafa:sixels",
            Self::Symbols => "chafa:symbols",
        }
    }

    pub fn chafa_arg(self) -> &'static str {
        match self {
            Self::Sixels => "sixels",
            Self::Symbols => "symbols",
        }
    }
}

/// Rendered image payload ready for display in Ratatui (`Symbols`) or direct Sixel overlay (`Sixels`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedImage {
    Sixels(Vec<u8>),
    Symbols(Vec<String>),
}

/// Returns `true` when `path` has an image extension previewable via `chafa`.
pub fn is_previewable_image(path: &Path) -> bool {
    let Some(ext) = extension_of(path) else {
        return false;
    };
    PREVIEWABLE_IMAGE_EXTENSIONS
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(&ext))
}

/// Resolves the initial rendering format from `[viewer] image_protocol` and terminal environment.
/// Returns `None` when `ImageProtocol::Off`.
pub fn resolve_effective_format(protocol: ImageProtocol) -> Option<ImageRenderFormat> {
    match protocol {
        ImageProtocol::Off => None,
        ImageProtocol::Sixel => Some(ImageRenderFormat::Sixels),
        ImageProtocol::Symbols => Some(ImageRenderFormat::Symbols),
        ImageProtocol::Auto => {
            if is_windows_terminal() {
                Some(ImageRenderFormat::Sixels)
            } else {
                Some(ImageRenderFormat::Symbols)
            }
        }
    }
}

/// Locates `chafa.exe` from explicit config, `PATH`, or common WinGet / Scoop install folders.
pub fn resolve_chafa_executable(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = configured {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
            if let Some(resolved) = resolve_executable(trimmed) {
                return Some(resolved);
            }
        }
    }

    if let Some(exe) = resolve_executable("chafa.exe") {
        return Some(exe);
    }

    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\chafa\chafa.exe"),
        PathBuf::from(r"C:\Program Files (x86)\chafa\chafa.exe"),
    ];
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        let base = Path::new(&local_app_data);
        candidates.push(
            base.join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("chafa.exe"),
        );
        candidates.push(base.join("Programs").join("chafa").join("chafa.exe"));
    }
    if let Some(user_profile) = env::var_os("USERPROFILE") {
        candidates.push(
            Path::new(&user_profile)
                .join("scoop")
                .join("shims")
                .join("chafa.exe"),
        );
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Builds the CLI arguments passed to `chafa.exe` for fitting `path` into `cols x rows`.
pub fn build_chafa_args(
    path: &Path,
    cols: u16,
    rows: u16,
    format: ImageRenderFormat,
) -> Vec<String> {
    let w = cols.max(10);
    let h = rows.max(4);
    let mut args = vec![
        format!("--format={}", format.chafa_arg()),
        format!("--size={w}x{h}"),
        "--animate=off".to_string(),
        "--polite=on".to_string(),
    ];
    if format == ImageRenderFormat::Symbols {
        args.push("--colors=full".to_string());
    }
    args.push("--".to_string());
    args.push(path.to_string_lossy().into_owned());
    args
}

/// Formats file size concisely for the image viewer title bar.
pub fn format_image_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    let b = bytes as f64;
    if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Renders `path` using `chafa.exe` to fit within `cols x rows` cells.
/// Returns `(RenderedImage, file_size_bytes)` or a user-facing error message.
pub fn render_image_with_chafa(
    path: &Path,
    cols: u16,
    rows: u16,
    format: ImageRenderFormat,
    config: &ViewerConfig,
    cancel_flag: &AtomicBool,
) -> Result<(RenderedImage, u64), String> {
    if cancel_flag.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    let meta = fs::metadata(path).map_err(|e| format!("Cannot read image: {e}"))?;
    let file_size = meta.len();
    let max_bytes = config.max_image_mb.saturating_mul(1024 * 1024);
    if max_bytes > 0 && file_size > max_bytes {
        return Err(format!(
            "Image exceeds {} MiB limit ({}); press 'o' to open with Windows default app",
            config.max_image_mb,
            format_image_size(file_size)
        ));
    }

    let chafa_exe = resolve_chafa_executable(config.chafa_path.as_deref()).ok_or_else(|| {
        "chafa.exe not found. Install with: winget install hpjansson.Chafa (or press 'o' to open with Windows default app)".to_string()
    })?;

    let args = build_chafa_args(path, cols, rows, format);
    let mut cmd = Command::new(&chafa_exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch chafa.exe: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let deadline = Instant::now() + CHAFA_TIMEOUT;

    let (status, out_bytes, err_bytes) = std::thread::scope(|s| {
        let out_handle = s.spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = stdout {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        });
        let err_handle = s.spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = stderr {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        });

        let wait_result = loop {
            if cancel_flag.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                break Err("Cancelled".to_string());
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                break Err("chafa timed out while rendering image".to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => break Err(format!("Failed waiting for chafa: {e}")),
            }
        };

        let out_bytes = out_handle.join().unwrap_or_default();
        let err_bytes = err_handle.join().unwrap_or_default();
        (wait_result, out_bytes, err_bytes)
    });

    let status = status?;
    if !status.success() {
        let stderr_msg = String::from_utf8_lossy(&err_bytes).trim().to_string();
        if stderr_msg.is_empty() {
            return Err(format!(
                "chafa failed to render image (exit code {:?})",
                status.code()
            ));
        }
        return Err(format!("chafa error: {stderr_msg}"));
    }

    let rendered = match format {
        ImageRenderFormat::Sixels => RenderedImage::Sixels(out_bytes),
        ImageRenderFormat::Symbols => {
            let text = String::from_utf8_lossy(&out_bytes);
            let lines: Vec<String> = text.lines().map(|l| l.replace('\t', "    ")).collect();
            RenderedImage::Symbols(lines)
        }
    };
    Ok((rendered, file_size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previewable_image_extensions_cover_standard_and_extended_formats() {
        for name in [
            "a.png", "B.JPG", "c.jpeg", "d.bmp", "e.gif", "f.webp", "g.ico", "h.tiff", "i.svg",
            "j.avif", "k.heic",
        ] {
            assert!(is_previewable_image(Path::new(name)), "{name}");
        }
        for name in ["README.md", "main.rs", "archive.zip", "app.exe", "Makefile"] {
            assert!(!is_previewable_image(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn build_chafa_args_formats_sixels_and_symbols_safely() {
        let p = Path::new(r"C:\work\my photos\-weird name.png");
        let sixel_args = build_chafa_args(p, 80, 24, ImageRenderFormat::Sixels);
        assert!(sixel_args.contains(&"--format=sixels".to_string()));
        assert!(sixel_args.contains(&"--size=80x24".to_string()));
        assert!(sixel_args.contains(&"--animate=off".to_string()));
        assert_eq!(sixel_args[sixel_args.len() - 2], "--");
        assert_eq!(
            sixel_args.last().unwrap(),
            r"C:\work\my photos\-weird name.png"
        );

        let sym_args = build_chafa_args(p, 60, 20, ImageRenderFormat::Symbols);
        assert!(sym_args.contains(&"--format=symbols".to_string()));
        assert!(sym_args.contains(&"--colors=full".to_string()));
    }

    #[test]
    fn render_image_rejects_oversized_file_before_invoking_chafa() {
        let tmp = tempfile::tempdir().unwrap();
        let big = tmp.path().join("huge.png");
        fs::write(&big, vec![0u8; 2 * 1024 * 1024]).unwrap();
        let cfg = ViewerConfig {
            max_image_mb: 1,
            ..ViewerConfig::default()
        };
        let cancel = AtomicBool::new(false);
        let err = render_image_with_chafa(&big, 80, 24, ImageRenderFormat::Symbols, &cfg, &cancel)
            .unwrap_err();
        assert!(err.contains("1 MiB limit"));
    }

    #[test]
    fn render_image_reports_install_hint_when_chafa_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let img = tmp.path().join("sample.png");
        fs::write(&img, b"fake").unwrap();
        let cfg = ViewerConfig {
            chafa_path: Some(r"C:\nonexistent\missing_chafa_binary.exe".to_string()),
            ..ViewerConfig::default()
        };
        // Only assert install hint if chafa is not installed elsewhere on PATH
        if resolve_chafa_executable(cfg.chafa_path.as_deref()).is_none() {
            let cancel = AtomicBool::new(false);
            let err =
                render_image_with_chafa(&img, 80, 24, ImageRenderFormat::Symbols, &cfg, &cancel)
                    .unwrap_err();
            assert!(err.contains("winget install hpjansson.Chafa"));
        }
    }
}
