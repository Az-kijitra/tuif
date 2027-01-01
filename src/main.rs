//! `tuif` binary entry point (SPEC-0300-0001).
//! Supports `--choosedir <FILE>` / `--cwd-file <FILE>` for PowerShell `cd on exit` integration.

use std::env;
use std::fs;
use std::io::{self, stdout, Write};
use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};
use ratatui::backend::CrosstermBackend;
use ratatui::{Terminal, TerminalOptions, Viewport};

use tuif::app::AppState;
use tuif::external_apps::{run_fuzzy_finder, spawn_cui_blocking};
use tuif::tui;
use tuif::tui::terminal_session::TerminalSession;

mod terminal_viewport;

struct CliArgs {
    start_dir: PathBuf,
    choosedir_file: Option<PathBuf>,
    show_help: bool,
    show_version: bool,
    open_config: bool,
    open_config_dir: bool,
    init_config: bool,
    split_pane: bool,
    pane_attach: bool,
    pane_worker: Option<String>,
    shell_props: Option<PathBuf>,
}

fn parse_args() -> CliArgs {
    let mut start_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from(r"C:\"));
    let mut choosedir_file = None;
    let mut show_help = false;
    let mut show_version = false;
    let mut open_config = false;
    let mut open_config_dir = false;
    let mut init_config = false;
    let mut split_pane = false;
    let mut pane_attach = false;
    let mut pane_worker = None;
    let mut shell_props = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => show_help = true,
            "-V" | "--version" => show_version = true,
            "-c" | "--config" => open_config = true,
            "--config-dir" => open_config_dir = true,
            "--init-config" => init_config = true,
            "--split" => split_pane = true,
            "--pane" => pane_attach = true,
            "--pane-worker" => {
                if let Some(ep) = args.next() {
                    pane_worker = Some(ep);
                }
            }
            "--shell-props" => {
                if let Some(p) = args.next() {
                    shell_props = Some(PathBuf::from(p));
                }
            }
            "--choosedir" | "--cwd-file" => {
                if let Some(p) = args.next() {
                    choosedir_file = Some(PathBuf::from(p));
                }
            }
            other if !other.starts_with('-') => {
                let candidate = PathBuf::from(other);
                if candidate.is_dir() {
                    start_dir = candidate;
                }
            }
            _ => {}
        }
    }

    CliArgs {
        start_dir,
        choosedir_file,
        show_help,
        show_version,
        open_config,
        open_config_dir,
        init_config,
        split_pane,
        pane_attach,
        pane_worker,
        shell_props,
    }
}

fn main() -> io::Result<()> {
    let cli = parse_args();
    if cli.show_version {
        println!("tuif {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if cli.show_help {
        println!(
            "tuif {} — Vim-like TUI File Manager for PowerShell",
            env!("CARGO_PKG_VERSION")
        );
        println!();
        println!("Usage: tuif [OPTIONS] [START_DIR]");
        println!();
        println!("Options:");
        println!("  -c, --config         Open config.toml in default text editor");
        println!("  --config-dir         Open configuration directory in File Explorer");
        println!(
            "  --init-config        Create config.toml from the template if it does not exist"
        );
        println!("  --choosedir <FILE>   Write the last visited directory to <FILE> on exit");
        println!("  --split              Open a Windows Terminal companion pane on startup");
        println!(
            "  --pane               Attach this pane as the companion pane for a running tuif"
        );
        println!("  -h, --help           Print help");
        println!("  -V, --version        Print version");
        return Ok(());
    }

    if let Some(target) = cli.shell_props {
        return tuif::external_apps::run_shell_properties_blocking(&target)
            .map_err(io::Error::other);
    }

    if let Some(endpoint) = cli.pane_worker {
        return tuif::pane_ipc::worker::run_pane_worker(Some(&endpoint));
    }
    if cli.pane_attach {
        return tuif::pane_ipc::worker::run_pane_worker(None);
    }

    if cli.init_config {
        let cfg_path = tuif::config::paths::config_path()?;
        if tuif::config::default_config::write_if_missing(&cfg_path)? {
            println!("Created {}", cfg_path.display());
        } else {
            println!("Already exists: {}", cfg_path.display());
        }
        return Ok(());
    }

    if cli.open_config_dir {
        let dir = tuif::config::paths::app_config_dir()?;
        println!("Configuration directory: {}", dir.display());
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
        }
        #[cfg(not(windows))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
        }
        return Ok(());
    }

    if cli.open_config {
        let cfg_path = tuif::config::paths::config_path()?;
        if let Err(e) = tuif::config::default_config::write_if_missing(&cfg_path) {
            eprintln!("Could not create {}: {e}", cfg_path.display());
        }
        println!("Opening config file: {}", cfg_path.display());
        if let Ok(editor) = env::var("EDITOR") {
            if !editor.trim().is_empty() {
                let mut parts = editor.split_whitespace();
                if let Some(cmd) = parts.next() {
                    let mut c = std::process::Command::new(cmd);
                    for p in parts {
                        c.arg(p);
                    }
                    c.arg(&cfg_path);
                    if c.status().is_ok() {
                        return Ok(());
                    }
                }
            }
        }
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "start", "", &cfg_path.to_string_lossy()])
                .status();
            if status.is_err() || !status.as_ref().map(|s| s.success()).unwrap_or(false) {
                let _ = std::process::Command::new("notepad.exe")
                    .arg(&cfg_path)
                    .status();
            }
        }
        #[cfg(not(windows))]
        {
            let _ = std::process::Command::new("xdg-open")
                .arg(&cfg_path)
                .status();
        }
        return Ok(());
    }

    // Own terminal state before the first operation that changes it. The guard
    // outlives Ratatui's Terminal and protects every subsequent ? return.
    let mut terminal_session = TerminalSession::new()?;
    terminal_session.install_panic_hook();
    terminal_session.enter()?;
    let backend = CrosstermBackend::new(stdout());
    let mut viewport = terminal_viewport::visible_area()?;
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Fixed(viewport),
        },
    )?;

    let mut app = AppState::new(cli.start_dir);
    app.update_viewport_size(viewport.width, viewport.height);
    if cli.split_pane {
        app.open_split_pane_now();
    }

    while !app.should_quit {
        app.poll_background_operation();
        app.poll_active_transfer();
        app.poll_pane_events();
        app.poll_image_render();

        if app.take_sixel_needs_clear() {
            terminal.clear()?;
        }

        let visible_area = terminal_viewport::visible_area()?;
        if visible_area != viewport {
            terminal.resize(visible_area)?;
            viewport = visible_area;
        }
        app.update_viewport_size(viewport.width, viewport.height);
        terminal.draw(|frame| tui::draw(frame, &app))?;

        if let Some((inner, generation, sixel_bytes)) = app.pending_sixel_to_paint(viewport) {
            let mut out = stdout();
            crossterm::execute!(out, crossterm::cursor::MoveTo(inner.x, inner.y))?;
            out.write_all(sixel_bytes)?;
            out.flush()?;
            app.mark_sixel_painted(inner, generation);
        }

        // Check if an external CUI tool (`pwsh`, `nvim`, `lazygit`, `bat`) was requested
        if let Some(launch) = app.pending_launch.take() {
            let res = terminal_session.with_suspended(|| {
                spawn_cui_blocking(
                    &launch.exe,
                    &launch.args,
                    &launch.working_dir,
                    launch.pause_on_exit,
                )
            })?;
            terminal.clear()?;
            app.reload_dir();
            match res {
                Ok(()) => {
                    app.status_message = format!("Returned from '{}'", launch.app_name);
                }
                Err(err_msg) => {
                    app.status_message = err_msg;
                }
            }
            continue;
        }

        // Check if a fuzzy search (`fzf` + `rg` + `bat`) was requested
        if let Some(fuzzy_req) = app.pending_fuzzy.take() {
            let res = terminal_session.with_suspended(|| run_fuzzy_finder(&fuzzy_req))?;
            terminal.clear()?;
            match res {
                Ok(Some(sel)) => {
                    app.apply_fuzzy_selection(sel);
                }
                Ok(None) => {
                    app.reload_dir();
                    app.status_message = "Fuzzy search cancelled".to_string();
                }
                Err(err_msg) => {
                    app.reload_dir();
                    app.status_message = err_msg;
                }
            }
            continue;
        }

        let poll_timeout = if app.active_transfer.is_some() || app.is_operation_running() {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(100)
        };

        if event::poll(poll_timeout)? {
            match event::read()? {
                Event::Key(key_event) => {
                    // On Windows, crossterm emits both Press and Release events; handle Press only.
                    if key_event.kind == KeyEventKind::Press {
                        app.handle_key_event(key_event);
                    }
                }
                Event::Mouse(mouse_event) => {
                    app.handle_mouse_event(mouse_event);
                }
                _ => {}
            }
        }
    }

    app.shutdown_pane_on_exit();
    terminal_session.restore()?;

    if app.should_cd_on_exit {
        if let Some(out_file) = cli.choosedir_file {
            let _ = fs::write(out_file, app.current_dir.to_string_lossy().as_bytes());
        }
    }

    Ok(())
}
