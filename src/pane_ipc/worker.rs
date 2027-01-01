//! Companion-pane worker (`tuif --pane-worker <port>:<token>` or `tuif --pane` / `tfp`).
//! Runs inside the adjacent Windows Terminal pane and dynamically switches roles between:
//! 1. Built-in file viewer (`leaf` Markdown preview / `bat` highlight / plain text)
//!    with both local and remote scrolling from the left `tuif` pane.
//! 2. Interactive CUI editor (`nvim`, etc.) with automatic focus return on exit.
//! 3. Live-streaming script runner (`.ps1` / `.bat` / `.cmd`) preserving scrollable output.
//! 4. Interactive shell (`pwsh`) returning to idle on `exit`.

use std::io::{self, stdout, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Terminal;

use crate::config::config_toml::ViewerConfig;
use crate::config::{config_toml, paths};
use crate::external_apps::{resolve_powershell_executable, spawn_cui_blocking};
use crate::pane_ipc::protocol::{read_frame, write_frame, PaneCommand, PaneEvent};
use crate::pane_ipc::wt::{read_session_file, wt_move_focus};
use crate::theme::Theme;
use crate::viewer::image::{
    format_image_size, is_previewable_image, render_image_with_chafa, resolve_effective_format,
    ImageRenderFormat, RenderedImage,
};
use crate::viewer::{classify, highlight, text};

const MAX_SCRIPT_LOG_LINES: usize = 20_000;

enum WorkerView {
    Idle,
    Viewer {
        title: String,
        is_markdown: bool,
        preview_mode: bool,
        raw_lines: Vec<String>,
        preview_lines: Option<Vec<String>>,
        scroll_y: usize,
        scroll_x: usize,
    },
    Image {
        path: PathBuf,
        title: String,
        format: ImageRenderFormat,
        file_size: u64,
        rendered: Option<RenderedImage>,
        error: Option<String>,
        render_cols: u16,
        render_rows: u16,
        generation: u64,
    },
    Script {
        title: String,
        lines: Arc<Mutex<Vec<String>>>,
        scroll_y: usize,
        scroll_x: usize,
        auto_scroll: bool,
        running: Arc<AtomicBool>,
        cancel_flag: Arc<AtomicBool>,
        exit_code: Arc<Mutex<Option<i32>>>,
        started_at: Instant,
        finished_elapsed_ms: Arc<Mutex<Option<u64>>>,
        notified_finish: bool,
    },
}

fn parse_endpoint(raw: &str) -> Result<(u16, String), String> {
    let Some((port_str, token)) = raw.split_once(':') else {
        return Err(format!(
            "Invalid --pane-worker endpoint '{raw}' (expected port:token)"
        ));
    };
    let port: u16 = port_str
        .parse()
        .map_err(|_| format!("Invalid port in endpoint '{raw}'"))?;
    if token.is_empty() {
        return Err("Empty session token in --pane-worker endpoint".to_string());
    }
    Ok((port, token.to_string()))
}

fn send_event(writer: &Arc<Mutex<TcpStream>>, ev: &PaneEvent) {
    if let Ok(mut guard) = writer.lock() {
        let _ = write_frame(&mut *guard, ev);
    }
}

/// Runs the companion-pane TUI worker.
/// Pass `endpoint = Some("port:token")` for `--pane-worker`, or `None` for `--pane` (`tfp`) auto-discovery.
pub fn run_pane_worker(endpoint: Option<&str>) -> io::Result<()> {
    let (port, token) = match endpoint {
        Some(raw) => {
            parse_endpoint(raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?
        }
        None => {
            match read_session_file() {
                Some(info) => (info.port, info.token),
                None => {
                    eprintln!("No active tuif session found. Launch `tuif` (or `tf`) in another pane first.");
                    return Ok(());
                }
            }
        }
    };

    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("Could not connect to tuif host on 127.0.0.1:{port}: {e}"),
        )
    })?;
    write_frame(&mut stream, &PaneEvent::Hello { token })?;
    let ack: PaneCommand = read_frame(&mut stream)?;
    let default_return_dir = match ack {
        PaneCommand::HelloAck {
            return_focus_direction,
        } => return_focus_direction,
        _ => "left".to_string(),
    };

    let mut reader_stream = stream.try_clone()?;
    let writer = Arc::new(Mutex::new(stream));
    let busy_reason: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let (cmd_tx, cmd_rx) = mpsc::channel::<PaneCommand>();
    let rd_writer = Arc::clone(&writer);
    let rd_busy = Arc::clone(&busy_reason);
    std::thread::spawn(move || loop {
        match read_frame::<_, PaneCommand>(&mut reader_stream) {
            Ok(cmd) => {
                // While an interactive editor/shell owns this pane, reject view/script/scroll
                // immediately instead of queueing stale updates behind the editor session.
                if let Ok(guard) = rd_busy.lock() {
                    if let Some(reason) = guard.as_ref() {
                        match cmd {
                            PaneCommand::Shutdown => {
                                let _ = cmd_tx.send(PaneCommand::Shutdown);
                                break;
                            }
                            _ => {
                                send_event(
                                    &rd_writer,
                                    &PaneEvent::Busy {
                                        reason: reason.clone(),
                                    },
                                );
                                continue;
                            }
                        }
                    }
                }
                let is_shutdown = matches!(cmd, PaneCommand::Shutdown);
                if cmd_tx.send(cmd).is_err() || is_shutdown {
                    break;
                }
            }
            Err(_) => {
                let _ = cmd_tx.send(PaneCommand::Shutdown);
                break;
            }
        }
    });

    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;

    let loaded_cfg = paths::config_path()
        .ok()
        .map(|p| config_toml::load(&p))
        .unwrap_or_default();
    let theme = loaded_cfg.theme;
    let viewer_cfg = loaded_cfg.viewer;

    let mut view = WorkerView::Idle;
    let mut img_mgr = WorkerImageManager::default();
    let mut should_exit = false;

    while !should_exit {
        // Poll async `chafa` image render completion and terminal resize refit.
        img_mgr.poll(&mut view, &terminal, &viewer_cfg);

        // Check if a running script just finished and notify the host once.
        if let WorkerView::Script {
            ref title,
            ref running,
            ref exit_code,
            ref finished_elapsed_ms,
            ref mut notified_finish,
            ..
        } = view
        {
            if !running.load(Ordering::Relaxed) && !*notified_finish {
                *notified_finish = true;
                let code = exit_code.lock().ok().and_then(|g| *g);
                let elapsed = finished_elapsed_ms
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .unwrap_or(0);
                send_event(
                    &writer,
                    &PaneEvent::ScriptFinished {
                        title: title.clone(),
                        exit_code: code,
                        elapsed_ms: elapsed,
                    },
                );
            }
        }

        // Process incoming commands from left `tuif` pane.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                PaneCommand::HelloAck { .. } => {}
                PaneCommand::Shutdown => {
                    cancel_if_running(&view);
                    img_mgr.cancel_and_mark_clear();
                    should_exit = true;
                    break;
                }
                PaneCommand::Cancel => {
                    cancel_if_running(&view);
                }
                PaneCommand::View { path } => {
                    if is_script_running(&view) {
                        send_event(
                            &writer,
                            &PaneEvent::Busy {
                                reason: "script is still running (press Ctrl+C to cancel)".into(),
                            },
                        );
                        continue;
                    }
                    let target_path = PathBuf::from(&path);
                    if is_previewable_image(&target_path) {
                        let Some(fmt) = resolve_effective_format(viewer_cfg.image_protocol) else {
                            send_event(
                                &writer,
                                &PaneEvent::ViewFailed {
                                    message: "Image preview is disabled in config.toml".to_string(),
                                },
                            );
                            continue;
                        };
                        let (cols, rows) = worker_image_inner_size(&terminal);
                        let (title, new_view) =
                            img_mgr.start_render(target_path, fmt, cols, rows, &viewer_cfg);
                        view = new_view;
                        send_event(&writer, &PaneEvent::ViewOpened { title });
                        continue;
                    }

                    img_mgr.cancel_and_mark_clear();
                    let width = terminal
                        .size()
                        .map(|s| s.width.saturating_sub(6).max(40) as usize)
                        .unwrap_or(80);
                    match load_viewer_state(&target_path, width) {
                        Ok((title, new_view)) => {
                            view = new_view;
                            send_event(&writer, &PaneEvent::ViewOpened { title });
                        }
                        Err(message) => {
                            send_event(&writer, &PaneEvent::ViewFailed { message });
                        }
                    }
                }
                PaneCommand::Scroll {
                    delta_y,
                    delta_x,
                    toggle_preview,
                } => {
                    if toggle_preview {
                        if let WorkerView::Image {
                            ref path, format, ..
                        } = view
                        {
                            let p = path.clone();
                            let next_fmt = format.toggle();
                            let (cols, rows) = worker_image_inner_size(&terminal);
                            let (_, new_view) =
                                img_mgr.start_render(p, next_fmt, cols, rows, &viewer_cfg);
                            view = new_view;
                            continue;
                        }
                    }
                    apply_scroll(&mut view, delta_y, delta_x, toggle_preview);
                }
                PaneCommand::RunScript {
                    title,
                    exe,
                    args,
                    working_dir,
                } => {
                    if is_script_running(&view) {
                        send_event(
                            &writer,
                            &PaneEvent::Busy {
                                reason: "another script is currently running".into(),
                            },
                        );
                        continue;
                    }
                    img_mgr.cancel_and_mark_clear();
                    view = start_streaming_script(title.clone(), exe, args, working_dir);
                    send_event(&writer, &PaneEvent::ScriptStarted { title });
                }
                PaneCommand::Edit {
                    app_name,
                    exe,
                    args,
                    working_dir,
                    return_focus_direction,
                } => {
                    cancel_if_running(&view);
                    img_mgr.cancel_and_mark_clear();
                    if let Ok(mut guard) = busy_reason.lock() {
                        *guard = Some(format!("editing with {app_name}"));
                    }
                    let _ = disable_raw_mode();
                    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
                    let res =
                        spawn_cui_blocking(Path::new(&exe), &args, Path::new(&working_dir), false);
                    let _ = enable_raw_mode();
                    let _ = execute!(terminal.backend_mut(), EnterAlternateScreen);
                    let _ = terminal.clear();
                    if let Ok(mut guard) = busy_reason.lock() {
                        *guard = None;
                    }
                    let (ok, message) = match res {
                        Ok(()) => (true, None),
                        Err(e) => (false, Some(e)),
                    };
                    send_event(
                        &writer,
                        &PaneEvent::EditFinished {
                            app_name,
                            ok,
                            message,
                        },
                    );
                    let back = return_focus_direction.unwrap_or_else(|| default_return_dir.clone());
                    wt_move_focus(&back);
                }
                PaneCommand::Shell {
                    working_dir,
                    return_focus_direction,
                } => {
                    cancel_if_running(&view);
                    img_mgr.cancel_and_mark_clear();
                    if let Ok(mut guard) = busy_reason.lock() {
                        *guard = Some("interactive shell".to_string());
                    }
                    let _ = disable_raw_mode();
                    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
                    if let Some(shell_exe) = resolve_powershell_executable() {
                        let _ = spawn_cui_blocking(
                            &shell_exe,
                            &["-NoLogo".to_string()],
                            Path::new(&working_dir),
                            false,
                        );
                    }
                    let _ = enable_raw_mode();
                    let _ = execute!(terminal.backend_mut(), EnterAlternateScreen);
                    let _ = terminal.clear();
                    if let Ok(mut guard) = busy_reason.lock() {
                        *guard = None;
                    }
                    send_event(&writer, &PaneEvent::ShellFinished);
                    let back = return_focus_direction.unwrap_or_else(|| default_return_dir.clone());
                    wt_move_focus(&back);
                }
            }
        }
        if should_exit {
            break;
        }

        if img_mgr.take_needs_clear() {
            terminal.clear()?;
        }
        let sixel_painted = img_mgr.sixel_painted;
        terminal.draw(|frame| draw_worker(frame, &mut view, &theme, sixel_painted))?;

        if let Some((inner, generation, bytes)) = img_mgr.pending_sixel(&view, &terminal) {
            let mut out = stdout();
            execute!(out, crossterm::cursor::MoveTo(inner.x, inner.y))?;
            out.write_all(bytes)?;
            out.flush()?;
            img_mgr.sixel_painted = Some((inner, generation));
        }

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    let page = terminal
                        .size()
                        .map(|s| s.height.saturating_sub(4).max(1) as i32)
                        .unwrap_or(20);
                    match (key.code, key.modifiers) {
                        (KeyCode::Char('c'), m) if m.contains(KeyModifiers::CONTROL) => {
                            cancel_if_running(&view);
                        }
                        (KeyCode::Char('q'), KeyModifiers::NONE) | (KeyCode::Esc, _) => {
                            if is_script_running(&view) {
                                cancel_if_running(&view);
                            } else {
                                should_exit = true;
                            }
                        }
                        (KeyCode::Down, _) | (KeyCode::Char('j'), KeyModifiers::NONE) => {
                            apply_scroll(&mut view, 1, 0, false);
                        }
                        (KeyCode::Up, _) | (KeyCode::Char('k'), KeyModifiers::NONE) => {
                            apply_scroll(&mut view, -1, 0, false);
                        }
                        (KeyCode::PageDown, _) => apply_scroll(&mut view, page, 0, false),
                        (KeyCode::PageUp, _) => apply_scroll(&mut view, -page, 0, false),
                        (KeyCode::Char('d'), m) if m.contains(KeyModifiers::CONTROL) => {
                            apply_scroll(&mut view, page / 2, 0, false);
                        }
                        (KeyCode::Char('u'), m) if m.contains(KeyModifiers::CONTROL) => {
                            apply_scroll(&mut view, -(page / 2), 0, false);
                        }
                        (KeyCode::Home, _) | (KeyCode::Char('g'), KeyModifiers::NONE) => {
                            apply_scroll(&mut view, i32::MIN / 2, 0, false);
                        }
                        (KeyCode::End, _) | (KeyCode::Char('G'), _) => {
                            apply_scroll(&mut view, i32::MAX / 2, 0, false);
                        }
                        (KeyCode::Right, _) | (KeyCode::Char('l'), KeyModifiers::NONE) => {
                            apply_scroll(&mut view, 0, 4, false);
                        }
                        (KeyCode::Left, _) | (KeyCode::Char('h'), KeyModifiers::NONE) => {
                            apply_scroll(&mut view, 0, -4, false);
                        }
                        (KeyCode::Char('m'), KeyModifiers::NONE) => {
                            if let WorkerView::Image {
                                ref path, format, ..
                            } = view
                            {
                                let p = path.clone();
                                let next_fmt = format.toggle();
                                let (cols, rows) = worker_image_inner_size(&terminal);
                                let (_, new_view) =
                                    img_mgr.start_render(p, next_fmt, cols, rows, &viewer_cfg);
                                view = new_view;
                            } else {
                                apply_scroll(&mut view, 0, 0, true);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    Ok(())
}

fn is_script_running(view: &WorkerView) -> bool {
    matches!(view, WorkerView::Script { running, .. } if running.load(Ordering::Relaxed))
}

fn cancel_if_running(view: &WorkerView) {
    if let WorkerView::Script { cancel_flag, .. } = view {
        cancel_flag.store(true, Ordering::Relaxed);
    }
}

fn load_viewer_state(path: &Path, width: usize) -> Result<(String, WorkerView), String> {
    use std::io::Read;
    let ext = classify::extension_of(path);
    let mut sample = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(65_536).read_to_end(&mut sample);
    }
    let kind = classify::decide_kind(ext.as_deref(), &sample);
    match kind {
        classify::ViewerKind::Text | classify::ViewerKind::Markdown => {
            let payload = text::read_text(path).map_err(|e| format!("Cannot read file: {e}"))?;
            let is_markdown = kind == classify::ViewerKind::Markdown;
            let raw_lines = highlight::highlight_with_bat(path, &payload.content);
            let preview_lines = if is_markdown {
                highlight::render_markdown_with_leaf(&payload.content, width)
            } else {
                None
            };
            let preview_mode = preview_lines.is_some();
            let title = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Viewer")
                .to_string();
            Ok((
                title.clone(),
                WorkerView::Viewer {
                    title,
                    is_markdown,
                    preview_mode,
                    raw_lines,
                    preview_lines,
                    scroll_y: 0,
                    scroll_x: 0,
                },
            ))
        }
        classify::ViewerKind::Image => {
            Err("Image preview is not supported in TUI companion pane".to_string())
        }
        classify::ViewerKind::OsOpen => {
            Err("Binary files cannot be displayed in the companion viewer".to_string())
        }
    }
}

fn start_streaming_script(
    title: String,
    exe: String,
    args: Vec<String>,
    working_dir: String,
) -> WorkerView {
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let running = Arc::new(AtomicBool::new(true));
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let exit_code = Arc::new(Mutex::new(None));
    let finished_elapsed_ms = Arc::new(Mutex::new(None));
    let started_at = Instant::now();

    let bg_lines = Arc::clone(&lines);
    let bg_running = Arc::clone(&running);
    let bg_cancel = Arc::clone(&cancel_flag);
    let bg_exit = Arc::clone(&exit_code);
    let bg_elapsed = Arc::clone(&finished_elapsed_ms);

    std::thread::spawn(move || {
        let mut cmd = Command::new(&exe);
        cmd.args(&args)
            .current_dir(PathBuf::from(&working_dir))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        match cmd.spawn() {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                std::thread::scope(|s| {
                    if let Some(out) = stdout {
                        let l = Arc::clone(&bg_lines);
                        s.spawn(move || {
                            let reader = BufReader::new(out);
                            for line in reader.lines().map_while(Result::ok) {
                                push_log_line(&l, line);
                            }
                        });
                    }
                    if let Some(err) = stderr {
                        let l = Arc::clone(&bg_lines);
                        s.spawn(move || {
                            let reader = BufReader::new(err);
                            for line in reader.lines().map_while(Result::ok) {
                                push_log_line(&l, format!("\x1b[31m{line}\x1b[0m"));
                            }
                        });
                    }

                    loop {
                        if bg_cancel.load(Ordering::Relaxed) {
                            let _ = child.kill();
                            let _ = child.wait();
                            push_log_line(
                                &bg_lines,
                                "\x1b[33m[Cancelled by user]\x1b[0m".to_string(),
                            );
                            break;
                        }
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                if let Ok(mut g) = bg_exit.lock() {
                                    *g = status.code();
                                }
                                break;
                            }
                            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                            Err(e) => {
                                push_log_line(&bg_lines, format!("\x1b[31mWait error: {e}\x1b[0m"));
                                break;
                            }
                        }
                    }
                });
            }
            Err(e) => {
                push_log_line(
                    &bg_lines,
                    format!("\x1b[31mFailed to launch '{exe}': {e}\x1b[0m"),
                );
            }
        }

        if let Ok(mut g) = bg_elapsed.lock() {
            *g = Some(started_at.elapsed().as_millis() as u64);
        }
        bg_running.store(false, Ordering::Relaxed);
    });

    WorkerView::Script {
        title,
        lines,
        scroll_y: 0,
        scroll_x: 0,
        auto_scroll: true,
        running,
        cancel_flag,
        exit_code,
        started_at,
        finished_elapsed_ms,
        notified_finish: false,
    }
}

fn push_log_line(lines: &Arc<Mutex<Vec<String>>>, line: String) {
    if let Ok(mut guard) = lines.lock() {
        if guard.len() >= MAX_SCRIPT_LOG_LINES {
            let drain_n = MAX_SCRIPT_LOG_LINES / 10;
            guard.drain(0..drain_n);
        }
        guard.push(line.replace('\t', "    "));
    }
}

fn apply_scroll(view: &mut WorkerView, delta_y: i32, delta_x: i32, toggle_preview: bool) {
    match view {
        WorkerView::Idle | WorkerView::Image { .. } => {}
        WorkerView::Viewer {
            is_markdown,
            preview_mode,
            raw_lines,
            preview_lines,
            scroll_y,
            scroll_x,
            ..
        } => {
            if toggle_preview && *is_markdown && preview_lines.is_some() {
                *preview_mode = !*preview_mode;
                *scroll_y = 0;
                *scroll_x = 0;
                return;
            }
            let total = if *preview_mode {
                preview_lines.as_ref().map_or(raw_lines.len(), Vec::len)
            } else {
                raw_lines.len()
            };
            let max_y = total.saturating_sub(1);
            *scroll_y = apply_signed_delta(*scroll_y, delta_y).min(max_y);
            *scroll_x = apply_signed_delta(*scroll_x, delta_x);
        }
        WorkerView::Script {
            lines,
            scroll_y,
            scroll_x,
            auto_scroll,
            ..
        } => {
            let total = lines.lock().map(|g| g.len()).unwrap_or(0);
            let max_y = total.saturating_sub(1);
            let next_y = apply_signed_delta(*scroll_y, delta_y).min(max_y);
            if delta_y < 0 {
                *auto_scroll = false;
            } else if next_y >= max_y {
                *auto_scroll = true;
            }
            *scroll_y = next_y;
            *scroll_x = apply_signed_delta(*scroll_x, delta_x);
        }
    }
}

fn apply_signed_delta(current: usize, delta: i32) -> usize {
    if delta >= 0 {
        current.saturating_add(delta as usize)
    } else {
        current.saturating_sub(delta.unsigned_abs() as usize)
    }
}

struct WorkerImageDone {
    generation: u64,
    result: Result<(RenderedImage, u64), String>,
}

#[derive(Default)]
struct WorkerImageManager {
    rx: Option<mpsc::Receiver<WorkerImageDone>>,
    cancel: Option<Arc<AtomicBool>>,
    generation: u64,
    sixel_painted: Option<(Rect, u64)>,
    needs_clear: bool,
}

fn worker_image_inner_rect(width: u16, height: u16) -> Rect {
    Rect {
        x: 1,
        y: 1,
        width: width.saturating_sub(2).max(1),
        height: height.saturating_sub(3).max(1),
    }
}

fn worker_image_inner_size(terminal: &Terminal<CrosstermBackend<io::Stdout>>) -> (u16, u16) {
    terminal
        .size()
        .map(|s| {
            let r = worker_image_inner_rect(s.width, s.height);
            (r.width, r.height)
        })
        .unwrap_or((78, 22))
}

impl WorkerImageManager {
    fn cancel_and_mark_clear(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.rx = None;
        if self.sixel_painted.is_some() {
            self.sixel_painted = None;
            self.needs_clear = true;
        }
    }

    fn take_needs_clear(&mut self) -> bool {
        let f = self.needs_clear;
        self.needs_clear = false;
        f
    }

    fn start_render(
        &mut self,
        path: PathBuf,
        format: ImageRenderFormat,
        cols: u16,
        rows: u16,
        viewer_cfg: &ViewerConfig,
    ) -> (String, WorkerView) {
        self.cancel_and_mark_clear();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let title = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Image")
            .to_string();
        let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let bg_cancel = Arc::clone(&cancel_flag);
        let cfg = viewer_cfg.clone();
        let bg_path = path.clone();
        let (tx, rx) = mpsc::channel();
        self.cancel = Some(cancel_flag);
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let result = render_image_with_chafa(&bg_path, cols, rows, format, &cfg, &bg_cancel);
            let _ = tx.send(WorkerImageDone { generation, result });
        });

        let view = WorkerView::Image {
            path,
            title: title.clone(),
            format,
            file_size,
            rendered: None,
            error: None,
            render_cols: cols,
            render_rows: rows,
            generation,
        };
        (title, view)
    }

    fn poll(
        &mut self,
        view: &mut WorkerView,
        terminal: &Terminal<CrosstermBackend<io::Stdout>>,
        viewer_cfg: &ViewerConfig,
    ) {
        if let Some(rx) = &self.rx {
            if let Ok(done) = rx.try_recv() {
                self.rx = None;
                self.cancel = None;
                if let WorkerView::Image {
                    ref mut rendered,
                    ref mut error,
                    ref mut file_size,
                    generation,
                    ..
                } = view
                {
                    if *generation == done.generation {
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

        let resize_req = if let WorkerView::Image {
            ref path,
            format,
            render_cols,
            render_rows,
            ..
        } = view
        {
            let (cols, rows) = worker_image_inner_size(terminal);
            if cols != *render_cols || rows != *render_rows {
                Some((path.clone(), *format, cols, rows))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((path, format, cols, rows)) = resize_req {
            let (_, new_view) = self.start_render(path, format, cols, rows, viewer_cfg);
            *view = new_view;
        }
    }

    fn pending_sixel<'a>(
        &self,
        view: &'a WorkerView,
        terminal: &Terminal<CrosstermBackend<io::Stdout>>,
    ) -> Option<(Rect, u64, &'a [u8])> {
        let WorkerView::Image {
            rendered: Some(RenderedImage::Sixels(ref bytes)),
            generation,
            ..
        } = view
        else {
            return None;
        };
        let size = terminal.size().ok()?;
        let inner = worker_image_inner_rect(size.width, size.height);
        if self.sixel_painted == Some((inner, *generation)) {
            return None;
        }
        Some((inner, *generation, bytes.as_slice()))
    }
}

fn draw_worker(
    frame: &mut ratatui::Frame,
    view: &mut WorkerView,
    theme: &Theme,
    sixel_painted: Option<(Rect, u64)>,
) {
    let area = frame.area();
    if theme.bg != Color::Reset {
        frame.render_widget(Block::default().style(Style::default().bg(theme.bg)), area);
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(1)])
        .split(area);
    let view_height = chunks[0].height.saturating_sub(2) as usize;
    let base_style = Style::default().fg(theme.file).bg(theme.bg);
    let status_style = Style::default()
        .fg(theme.status_bar_fg)
        .bg(theme.status_bar_bg);

    match view {
        WorkerView::Idle => {
            let text = vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  tuif Companion Pane — Connected",
                    Style::default()
                        .fg(theme.border)
                        .bg(theme.bg)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from("  Operate in the tuif pane to display:"),
                Line::from("   • Enter         : File & image viewer (leaf / bat / chafa)"),
                Line::from("   • e             : Run .ps1 / .bat / .cmd / .py script output"),
                Line::from(
                    "   • Ctrl+Alt+V/M  : Open Neovim / Microsoft Edit here (auto-returns focus)",
                ),
                Line::from("   • Alt+J / Alt+K : Scroll this pane from tuif"),
                Line::from("   • Alt+P         : Toggle live preview on cursor move"),
            ];
            let p = Paragraph::new(text).style(base_style).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border))
                    .style(Style::default().bg(theme.bg))
                    .title(" tuif Companion "),
            );
            frame.render_widget(p, chunks[0]);
            let status = Paragraph::new(" Ready | q/Esc: Close companion pane").style(status_style);
            frame.render_widget(status, chunks[1]);
        }
        WorkerView::Viewer {
            title,
            is_markdown,
            preview_mode,
            raw_lines,
            preview_lines,
            scroll_y,
            scroll_x,
        } => {
            let (lines, active_preview) = match (*preview_mode, preview_lines.as_ref()) {
                (true, Some(prev)) => (prev.as_slice(), true),
                _ => (raw_lines.as_slice(), false),
            };
            let visible: Vec<Line> = lines
                .iter()
                .enumerate()
                .skip(*scroll_y)
                .take(view_height)
                .map(|(idx, line)| {
                    let mut spans = if active_preview {
                        vec![Span::raw("  ")]
                    } else {
                        vec![Span::styled(
                            format!("{:>5} │ ", idx + 1),
                            Style::default().fg(theme.border_inactive),
                        )]
                    };
                    spans.extend(highlight::parse_ansi_line_with_scroll(line, *scroll_x));
                    Line::from(spans)
                })
                .collect();

            let mode_tag = if *is_markdown {
                if active_preview {
                    " [Preview: leaf]"
                } else {
                    " [Raw: bat]"
                }
            } else {
                ""
            };
            let header = format!(
                " Viewer: {title}{mode_tag} ({}/{}) ",
                (*scroll_y + 1).min(lines.len().max(1)),
                lines.len()
            );
            let p = Paragraph::new(visible).style(base_style).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border))
                    .style(Style::default().bg(theme.bg))
                    .title(header),
            );
            frame.render_widget(p, chunks[0]);
            let md_hint = if *is_markdown { " | m:Toggle MD" } else { "" };
            let status = Paragraph::new(format!(
                " j/k:Scroll | h/l:Pan | PgUp/PgDn{md_hint} | q:Close"
            ))
            .style(status_style);
            frame.render_widget(status, chunks[1]);
        }
        WorkerView::Image {
            title,
            format,
            file_size,
            rendered,
            error,
            generation,
            ..
        } => {
            let size_str = format_image_size(*file_size);
            let state_tag = if error.is_some() {
                "Error"
            } else if rendered.is_none() {
                "Loading..."
            } else {
                format.label()
            };
            let header = format!(" Image: {title} ({size_str}) [{state_tag}] ");
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.border))
                .style(Style::default().fg(theme.file).bg(theme.bg))
                .title(header);
            let inner = block.inner(chunks[0]);

            match (rendered.as_ref(), error.as_ref()) {
                (Some(RenderedImage::Symbols(lines)), _) => {
                    let visible: Vec<Line> = lines
                        .iter()
                        .take(inner.height as usize)
                        .map(|line| Line::from(highlight::parse_ansi_line_with_scroll(line, 0)))
                        .collect();
                    let p = Paragraph::new(visible).style(base_style).block(block);
                    frame.render_widget(p, chunks[0]);
                }
                (Some(RenderedImage::Sixels(_)), _) => {
                    frame.render_widget(block, chunks[0]);
                    if sixel_painted == Some((inner, *generation)) {
                        let buf = frame.buffer_mut();
                        for y in inner.y..inner.bottom() {
                            for x in inner.x..inner.right() {
                                if let Some(cell) = buf.cell_mut((x, y)) {
                                    cell.set_skip(true);
                                }
                            }
                        }
                    }
                }
                (None, Some(err_msg)) => {
                    let lines = vec![
                        Line::from(""),
                        Line::from(Span::styled(
                            format!("  {err_msg}"),
                            Style::default().fg(theme.tree_cursor).bg(theme.bg),
                        )),
                    ];
                    let p = Paragraph::new(lines).style(base_style).block(block);
                    frame.render_widget(p, chunks[0]);
                }
                (None, None) => {
                    let lines = vec![
                        Line::from(""),
                        Line::from(Span::styled(
                            "  Rendering image with chafa...",
                            Style::default().fg(theme.border).bg(theme.bg),
                        )),
                    ];
                    let p = Paragraph::new(lines).style(base_style).block(block);
                    frame.render_widget(p, chunks[0]);
                }
            }
            let status = Paragraph::new(" m:Toggle Sixel/Symbols | q/Esc:Close companion pane")
                .style(status_style);
            frame.render_widget(status, chunks[1]);
        }
        WorkerView::Script {
            title,
            lines,
            scroll_y,
            scroll_x,
            auto_scroll,
            running,
            exit_code,
            started_at,
            finished_elapsed_ms,
            ..
        } => {
            let snapshot = lines.lock().map(|g| g.clone()).unwrap_or_default();
            if *auto_scroll && snapshot.len() > view_height {
                *scroll_y = snapshot.len().saturating_sub(view_height);
            }
            let visible: Vec<Line> = snapshot
                .iter()
                .skip(*scroll_y)
                .take(view_height)
                .map(|line| Line::from(highlight::parse_ansi_line_with_scroll(line, *scroll_x)))
                .collect();

            let is_running = running.load(Ordering::Relaxed);
            let state_tag = if is_running {
                format!("Running... {:.1}s", started_at.elapsed().as_secs_f64())
            } else {
                let code = exit_code.lock().ok().and_then(|g| *g);
                let ms = finished_elapsed_ms
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    .unwrap_or(0);
                match code {
                    Some(c) => format!("Exit {c} ({:.2}s)", ms as f64 / 1000.0),
                    None => format!("Terminated ({:.2}s)", ms as f64 / 1000.0),
                }
            };
            let border_color = if is_running {
                theme.tree_cursor
            } else if exit_code.lock().ok().and_then(|g| *g) == Some(0) {
                theme.executable
            } else {
                Color::Red
            };
            let header = format!(" Script: {title} [{state_tag}] ({} lines) ", snapshot.len());
            let p = Paragraph::new(visible).style(base_style).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .style(Style::default().bg(theme.bg))
                    .title(header),
            );
            frame.render_widget(p, chunks[0]);
            let hint = if is_running {
                " Ctrl+C:Cancel | j/k:Scroll"
            } else {
                " j/k:Scroll | g/G:Top/Bottom | q:Close"
            };
            let status = Paragraph::new(hint).style(status_style);
            frame.render_widget(status, chunks[1]);
        }
    }
}
