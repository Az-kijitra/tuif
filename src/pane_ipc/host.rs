//! Companion-pane host owned by the main `tuif` process.
//! Listens on a loopback TCP socket (`127.0.0.1:0`) authenticated with a 128-bit random token,
//! accepts either an auto-spawned `--pane-worker` or a manually attached `tuif --pane` (`tfp`),
//! and exchanges framed TOML commands/events with zero `unsafe` code.

use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::config_toml::PaneConfig;
use crate::pane_ipc::protocol::{read_frame, write_frame, PaneCommand, PaneEvent};
use crate::pane_ipc::wt::{
    focus_directions, generate_session_token, is_vertical_split, is_windows_terminal,
    remove_session_file_if_owned, spawn_wt_split_pane, write_session_file, wt_move_focus,
    PaneSessionInfo,
};

/// Notifications delivered from the background socket thread to `AppState::poll_pane_events`.
#[derive(Debug, Clone)]
pub enum HostNotification {
    Connected,
    Disconnected,
    Event(PaneEvent),
}

pub struct PaneHost {
    port: u16,
    token: String,
    pid: u32,
    vertical: bool,
    connected: Arc<AtomicBool>,
    writer: Arc<Mutex<Option<TcpStream>>>,
    events_rx: mpsc::Receiver<HostNotification>,
    stop_flag: Arc<AtomicBool>,
}

impl PaneHost {
    /// Starts a lightweight loopback listener on `127.0.0.1:0` and publishes session metadata
    /// so `tuif --pane` (`tfp`) can attach at any time. Does not open any split pane yet.
    pub fn start_listening(config: &PaneConfig, term_width: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = generate_session_token();
        let pid = std::process::id();
        let vertical = is_vertical_split(config.direction, term_width, config.min_auto_split_width);
        let (_, host_dir) = focus_directions(vertical);

        let connected = Arc::new(AtomicBool::new(false));
        let writer: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (events_tx, events_rx) = mpsc::channel();

        if !cfg!(test) {
            write_session_file(&PaneSessionInfo {
                pid,
                port,
                token: token.clone(),
                wt_session: std::env::var("WT_SESSION").ok(),
                return_focus_direction: host_dir.to_string(),
            });
        }

        let accept_token = token.clone();
        let accept_connected = Arc::clone(&connected);
        let accept_writer = Arc::clone(&writer);
        let accept_stop = Arc::clone(&stop_flag);
        let return_dir = host_dir.to_string();

        std::thread::spawn(move || {
            while !accept_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _addr)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        let hello: Result<PaneEvent, _> = read_frame(&mut stream);
                        let Ok(PaneEvent::Hello { token: peer_token }) = hello else {
                            continue;
                        };
                        if peer_token != accept_token {
                            continue;
                        }
                        let _ = stream.set_read_timeout(None);
                        if write_frame(
                            &mut stream,
                            &PaneCommand::HelloAck {
                                return_focus_direction: return_dir.clone(),
                            },
                        )
                        .is_err()
                        {
                            continue;
                        }
                        let Ok(mut reader_stream) = stream.try_clone() else {
                            continue;
                        };
                        if let Ok(mut guard) = accept_writer.lock() {
                            *guard = Some(stream);
                        }
                        accept_connected.store(true, Ordering::Relaxed);
                        let _ = events_tx.send(HostNotification::Connected);

                        let rd_connected = Arc::clone(&accept_connected);
                        let rd_writer = Arc::clone(&accept_writer);
                        let rd_tx = events_tx.clone();
                        std::thread::spawn(move || {
                            while let Ok(ev) = read_frame::<_, PaneEvent>(&mut reader_stream) {
                                if rd_tx.send(HostNotification::Event(ev)).is_err() {
                                    break;
                                }
                            }
                            if let Ok(mut guard) = rd_writer.lock() {
                                *guard = None;
                            }
                            rd_connected.store(false, Ordering::Relaxed);
                            let _ = rd_tx.send(HostNotification::Disconnected);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            port,
            token,
            pid,
            vertical,
            connected,
            writer,
            events_rx,
            stop_flag,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn return_focus_direction(&self) -> &'static str {
        focus_directions(self.vertical).1
    }

    pub fn companion_focus_direction(&self) -> &'static str {
        focus_directions(self.vertical).0
    }

    /// Spawns a Windows Terminal split pane running `tuif --pane-worker <port>:<token>`
    /// and waits briefly for the handshake. Returns `Ok(())` once connected.
    pub fn spawn_companion_pane(
        &mut self,
        config: &PaneConfig,
        term_width: u16,
        keep_focus_on_host: bool,
    ) -> Result<(), String> {
        if self.is_connected() {
            return Ok(());
        }
        if !is_windows_terminal() {
            return Err("Split pane requires Windows Terminal (WT_SESSION not found)".to_string());
        }
        let tuif_exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate current tuif.exe: {e}"))?;
        let vertical = is_vertical_split(config.direction, term_width, config.min_auto_split_width);
        self.vertical = vertical;
        spawn_wt_split_pane(
            &tuif_exe,
            self.port,
            &self.token,
            vertical,
            config.size_percent,
        )?;

        let deadline = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < deadline {
            if self.is_connected() {
                if keep_focus_on_host {
                    wt_move_focus(self.return_focus_direction());
                }
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Err("Timed out waiting for companion pane to connect".to_string())
    }

    /// Moves Windows Terminal focus to the companion pane.
    pub fn focus_companion(&self) {
        if is_windows_terminal() {
            wt_move_focus(self.companion_focus_direction());
        }
    }

    /// Sends a command to the connected companion pane. Marks disconnected on pipe error.
    pub fn send(&self, cmd: &PaneCommand) -> Result<(), String> {
        let mut guard = self
            .writer
            .lock()
            .map_err(|_| "Companion pane lock poisoned".to_string())?;
        let Some(stream) = guard.as_mut() else {
            self.connected.store(false, Ordering::Relaxed);
            return Err("Companion pane is not connected".to_string());
        };
        if let Err(e) = write_frame(stream, cmd) {
            *guard = None;
            self.connected.store(false, Ordering::Relaxed);
            return Err(format!("Companion pane disconnected: {e}"));
        }
        Ok(())
    }

    /// Drains pending notifications from the companion pane without blocking.
    pub fn poll_notifications(&self) -> Vec<HostNotification> {
        let mut out = Vec::new();
        while let Ok(note) = self.events_rx.try_recv() {
            out.push(note);
        }
        out
    }

    /// Asks the connected companion pane to close cleanly.
    pub fn shutdown_companion(&self) {
        if self.is_connected() {
            let _ = self.send(&PaneCommand::Shutdown);
        }
        if let Ok(mut guard) = self.writer.lock() {
            *guard = None;
        }
        self.connected.store(false, Ordering::Relaxed);
    }
}

impl Drop for PaneHost {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if !cfg!(test) {
            remove_session_file_if_owned(self.pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_accepts_authenticated_peer_and_exchanges_frames() {
        let cfg = PaneConfig::default();
        let host = PaneHost::start_listening(&cfg, 140).unwrap();
        assert!(!host.is_connected());

        // Reject wrong token
        let mut bad = TcpStream::connect(("127.0.0.1", host.port())).unwrap();
        write_frame(
            &mut bad,
            &PaneEvent::Hello {
                token: "wrong-token".into(),
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(!host.is_connected());

        // Accept valid token
        let mut peer = TcpStream::connect(("127.0.0.1", host.port())).unwrap();
        write_frame(
            &mut peer,
            &PaneEvent::Hello {
                token: host.token().to_string(),
            },
        )
        .unwrap();
        let ack: PaneCommand = read_frame(&mut peer).unwrap();
        assert!(matches!(ack, PaneCommand::HelloAck { .. }));

        let deadline = Instant::now() + Duration::from_secs(2);
        while !host.is_connected() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(host.is_connected());

        host.send(&PaneCommand::View {
            path: "README.md".into(),
        })
        .unwrap();
        let recv_cmd: PaneCommand = read_frame(&mut peer).unwrap();
        assert_eq!(
            recv_cmd,
            PaneCommand::View {
                path: "README.md".into()
            }
        );

        write_frame(
            &mut peer,
            &PaneEvent::ViewOpened {
                title: "README.md".into(),
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(60));
        let notes = host.poll_notifications();
        assert!(notes.iter().any(|n| matches!(
            n,
            HostNotification::Event(PaneEvent::ViewOpened { title }) if title == "README.md"
        )));

        // Closing peer updates connected state
        drop(peer);
        let deadline = Instant::now() + Duration::from_secs(2);
        while host.is_connected() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(!host.is_connected());
    }
}
