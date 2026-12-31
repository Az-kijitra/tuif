//! Windows Terminal companion split-pane integration in `AppState`:
//! handles manual toggle (`Ctrl+\`), `--split` startup, `auto` lazy split,
//! remote scrolling (`Alt+J`/`Alt+K`), debounced live preview (`Alt+P`),
//! event polling, and automatic shutdown on exit.

use super::*;
use crate::config::config_toml::PaneMode;
use crate::pane_ipc::host::{HostNotification, PaneHost};
use crate::pane_ipc::protocol::{PaneCommand, PaneEvent};
use crate::pane_ipc::wt::is_windows_terminal;

const LIVE_PREVIEW_DEBOUNCE: Duration = Duration::from_millis(120);

impl AppState {
    /// Returns `true` when a companion pane is currently connected and ready.
    pub fn is_companion_pane_connected(&self) -> bool {
        self.pane_host.as_ref().is_some_and(PaneHost::is_connected)
    }

    /// Ensures a companion pane is available according to `self.pane.mode`.
    /// - In `PaneMode::Off`: always returns `false`.
    /// - If already connected (via `--split`, `Ctrl+\`, or `tfp`): returns `true`.
    /// - In `PaneMode::Auto`: spawns a split pane inside Windows Terminal when `term_width >= min_auto_split_width`.
    /// - In `PaneMode::Manual`: returns `false` unless already connected.
    pub(super) fn ensure_companion_pane(&mut self, keep_focus_on_host: bool) -> bool {
        if self.pane.mode == PaneMode::Off {
            return false;
        }
        if self.is_companion_pane_connected() {
            return true;
        }
        if self.pane.mode != PaneMode::Auto {
            return false;
        }
        if !is_windows_terminal() || self.term_width < self.pane.min_auto_split_width {
            return false;
        }
        self.spawn_or_connect_companion(keep_focus_on_host).is_ok()
    }

    fn spawn_or_connect_companion(&mut self, keep_focus_on_host: bool) -> Result<(), String> {
        if self.pane_host.is_none() {
            let host = PaneHost::start_listening(&self.pane, self.term_width)
                .map_err(|e| format!("Failed to start companion pane listener: {e}"))?;
            self.pane_host = Some(host);
        }
        if let Some(host) = self.pane_host.as_mut() {
            host.spawn_companion_pane(&self.pane, self.term_width, keep_focus_on_host)?;
        }
        Ok(())
    }

    /// Opens the Windows Terminal companion pane immediately (used by `--split` and `Ctrl+\`).
    pub fn open_split_pane_now(&mut self) {
        if self.pane.mode == PaneMode::Off {
            self.status_message =
                "Split pane is disabled in config.toml ([pane] mode = \"off\")".to_string();
            return;
        }
        match self.spawn_or_connect_companion(true) {
            Ok(()) => {
                self.status_message =
                    "Companion pane opened (Enter:View, e:Run, Alt+J/K:Scroll, Ctrl+\\:Close)"
                        .to_string();
                if self.live_preview_enabled {
                    self.send_focused_live_preview();
                }
            }
            Err(e) => {
                self.status_message = e;
            }
        }
    }

    /// Toggles the Windows Terminal companion split pane (`Ctrl+\`).
    pub fn toggle_split_pane(&mut self) {
        if self.is_companion_pane_connected() {
            if let Some(host) = &self.pane_host {
                host.shutdown_companion();
            }
            self.last_live_preview_path = None;
            self.status_message = "Companion pane closed".to_string();
        } else {
            self.open_split_pane_now();
        }
    }

    /// Toggles cursor-following live preview in the companion pane (`Alt+P`).
    pub fn toggle_live_preview(&mut self) {
        self.live_preview_enabled = !self.live_preview_enabled;
        self.last_live_preview_path = None;
        if self.live_preview_enabled {
            self.status_message = if self.is_companion_pane_connected() {
                self.send_focused_live_preview();
                "Live preview: ON (following cursor in companion pane)".to_string()
            } else {
                "Live preview: ON (press Ctrl+\\ or run `tfp` in another pane to connect)"
                    .to_string()
            };
        } else {
            self.status_message = "Live preview: OFF".to_string();
        }
    }

    /// Remotely scrolls the companion pane without moving focus (`Alt+J` / `Alt+K`).
    pub fn scroll_companion_pane(&mut self, delta_y: i32) {
        let Some(host) = &self.pane_host else {
            self.status_message =
                "No companion pane connected (press Ctrl+\\ or run `tfp`)".to_string();
            return;
        };
        if !host.is_connected() {
            self.status_message =
                "No companion pane connected (press Ctrl+\\ or run `tfp`)".to_string();
            return;
        }
        if let Err(e) = host.send(&PaneCommand::Scroll {
            delta_y,
            delta_x: 0,
            toggle_preview: false,
        }) {
            self.status_message = e;
        }
    }

    /// Polls incoming notifications from the companion pane and dispatches debounced live previews.
    pub fn poll_pane_events(&mut self) {
        let notifications = match &self.pane_host {
            Some(host) => host.poll_notifications(),
            None => Vec::new(),
        };

        let mut should_reload = false;
        let mut trigger_preview = false;

        for note in notifications {
            match note {
                HostNotification::Connected => {
                    self.status_message =
                        "Companion pane connected (Enter:View, e:Run, Alt+J/K:Scroll)".to_string();
                    if self.live_preview_enabled {
                        trigger_preview = true;
                    }
                }
                HostNotification::Disconnected => {
                    self.last_live_preview_path = None;
                    self.status_message = "Companion pane disconnected".to_string();
                }
                HostNotification::Event(ev) => match ev {
                    PaneEvent::Hello { .. } => {}
                    PaneEvent::Busy { reason } => {
                        self.status_message = format!("Companion pane busy ({reason})");
                    }
                    PaneEvent::ViewOpened { title } => {
                        self.status_message = format!("Viewing in companion pane: {title}");
                    }
                    PaneEvent::ViewFailed { message } => {
                        self.status_message = message;
                    }
                    PaneEvent::EditFinished {
                        app_name,
                        ok,
                        message,
                    } => {
                        should_reload = true;
                        self.status_message = if ok {
                            format!("Returned from '{app_name}'")
                        } else {
                            message.unwrap_or_else(|| format!("'{app_name}' failed"))
                        };
                    }
                    PaneEvent::ScriptStarted { title } => {
                        self.status_message = format!("Running script in companion pane: {title}");
                    }
                    PaneEvent::ScriptFinished {
                        title,
                        exit_code,
                        elapsed_ms,
                    } => {
                        should_reload = true;
                        let secs = elapsed_ms as f64 / 1000.0;
                        self.status_message = match exit_code {
                            Some(code) => {
                                format!("Script '{title}' finished (exit {code}, {secs:.2}s)")
                            }
                            None => format!("Script '{title}' terminated ({secs:.2}s)"),
                        };
                    }
                    PaneEvent::ShellFinished => {
                        should_reload = true;
                        self.status_message = "Returned from companion shell".to_string();
                    }
                },
            }
        }

        if should_reload {
            self.reload_dir();
        }
        if trigger_preview {
            self.send_focused_live_preview();
        }

        // Debounced cursor-following live preview
        if self.live_preview_enabled
            && self.overlay == OverlayMode::None
            && self.focus_pane == FocusPane::FileList
            && !self.is_remote()
            && self.is_companion_pane_connected()
        {
            let focused_file = self
                .focused_entry()
                .filter(|e| e.entry_type == EntryType::File)
                .map(|e| e.path.clone());
            if focused_file != self.last_live_preview_path {
                match self.live_preview_dirty_at {
                    None => self.live_preview_dirty_at = Some(Instant::now()),
                    Some(since) if since.elapsed() >= LIVE_PREVIEW_DEBOUNCE => {
                        self.live_preview_dirty_at = None;
                        self.send_focused_live_preview();
                    }
                    _ => {}
                }
            } else {
                self.live_preview_dirty_at = None;
            }
        }
    }

    fn send_focused_live_preview(&mut self) {
        if self.is_remote() || self.focus_pane != FocusPane::FileList {
            return;
        }
        let Some(entry) = self.focused_entry().cloned() else {
            return;
        };
        if entry.entry_type != EntryType::File {
            return;
        }
        self.last_live_preview_path = Some(entry.path.clone());
        if let Some(host) = &self.pane_host {
            if host.is_connected() {
                let _ = host.send(&PaneCommand::View {
                    path: entry.path.to_string_lossy().into_owned(),
                });
            }
        }
    }

    /// Cleanly closes the companion pane on `tuif` exit when `close_on_exit = true`.
    pub fn shutdown_pane_on_exit(&mut self) {
        if self.pane.close_on_exit {
            if let Some(host) = &self.pane_host {
                host.shutdown_companion();
            }
        }
        self.pane_host = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane_ipc::protocol::{read_frame, write_frame};
    use std::net::TcpStream;

    #[test]
    fn connected_companion_pane_routes_viewer_scroll_and_script() {
        let tmp = tempfile::tempdir().unwrap();
        let txt = tmp.path().join("a_readme.txt");
        let ps1 = tmp.path().join("b_run.ps1");
        std::fs::write(&txt, "hello companion\n").unwrap();
        std::fs::write(&ps1, "Write-Host 'ok'\n").unwrap();

        let mut app = AppState::new(tmp.path().to_path_buf());
        let host = PaneHost::start_listening(&app.pane, 140).unwrap();
        let port = host.port();
        let token = host.token().to_string();
        app.pane_host = Some(host);

        // Connect a mock companion worker
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write_frame(&mut peer, &PaneEvent::Hello { token }).unwrap();
        let ack: PaneCommand = read_frame(&mut peer).unwrap();
        assert!(matches!(ack, PaneCommand::HelloAck { .. }));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !app.is_companion_pane_connected() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(app.is_companion_pane_connected());

        // 1. Enter on `a_readme.txt` routes View to companion pane instead of opening fullscreen Viewer
        app.open_in_viewer(&txt);
        assert_eq!(app.overlay, OverlayMode::None);
        let cmd1: PaneCommand = read_frame(&mut peer).unwrap();
        assert_eq!(
            cmd1,
            PaneCommand::View {
                path: txt.to_string_lossy().into_owned()
            }
        );

        // 2. Remote scroll sends Scroll command without losing focus
        app.execute_action(ActionId::PaneScrollDown);
        let cmd2: PaneCommand = read_frame(&mut peer).unwrap();
        assert_eq!(
            cmd2,
            PaneCommand::Scroll {
                delta_y: 3,
                delta_x: 0,
                toggle_preview: false
            }
        );

        // 3. Non-admin script routes RunScript to companion pane instead of pending_launch
        app.execute_run_script(&ps1, false);
        assert!(app.pending_launch.is_none());
        let cmd3: PaneCommand = read_frame(&mut peer).unwrap();
        assert!(matches!(cmd3, PaneCommand::RunScript { title, .. } if title == "b_run.ps1"));

        // 4. Busy event from worker updates status bar
        write_frame(
            &mut peer,
            &PaneEvent::Busy {
                reason: "editing with Neovim".into(),
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        app.poll_pane_events();
        assert!(app.status_message.contains("busy"));

        // 5. Shutdown sends Shutdown frame cleanly
        app.shutdown_pane_on_exit();
        let cmd4: PaneCommand = read_frame(&mut peer).unwrap();
        assert_eq!(cmd4, PaneCommand::Shutdown);
    }
}
