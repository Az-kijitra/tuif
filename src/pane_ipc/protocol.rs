//! Length-prefixed TOML IPC framing for communication between the main `tuif` pane
//! and the Windows Terminal companion pane (`tuif --pane-worker` / `tuif --pane`).

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

/// Maximum single IPC frame size (4 MiB) to guard against malformed streams.
const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Commands sent from the main `tuif` pane to the companion pane worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PaneCommand {
    /// Confirms worker authentication and reports the host's active split orientation.
    HelloAck { return_focus_direction: String },
    /// Opens or updates a file in the companion pane's viewer (`leaf` / `bat` / plain text).
    View { path: String },
    /// Remotely scrolls or toggles Markdown preview mode in the companion pane without moving focus.
    Scroll {
        delta_y: i32,
        delta_x: i32,
        toggle_preview: bool,
    },
    /// Runs an interactive CUI editor (`nvim`, etc.) inside the companion pane.
    Edit {
        app_name: String,
        exe: String,
        args: Vec<String>,
        working_dir: String,
        return_focus_direction: Option<String>,
    },
    /// Runs a non-admin script (`.ps1`, `.bat`, `.cmd`) in the companion pane and streams output.
    RunScript {
        title: String,
        exe: String,
        args: Vec<String>,
        working_dir: String,
    },
    /// Opens an interactive shell (`pwsh`) in the companion pane, returning to idle on exit.
    Shell {
        working_dir: String,
        return_focus_direction: Option<String>,
    },
    /// Cancels a currently running script in the companion pane.
    Cancel,
    /// Cleanly terminates the companion pane worker so Windows Terminal closes the pane.
    Shutdown,
}

/// Events sent from the companion pane worker back to the main `tuif` pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum PaneEvent {
    /// Initial handshake carrying the per-session random auth token.
    Hello { token: String },
    /// Companion pane refused to interrupt an active interactive session (e.g. `nvim`).
    Busy { reason: String },
    /// Companion pane opened a file in its viewer.
    ViewOpened { title: String },
    /// Companion pane failed to open a file in its viewer.
    ViewFailed { message: String },
    /// Interactive CUI editor exited.
    EditFinished {
        app_name: String,
        ok: bool,
        message: Option<String>,
    },
    /// Non-admin script started streaming output in the companion pane.
    ScriptStarted { title: String },
    /// Non-admin script finished running in the companion pane.
    ScriptFinished {
        title: String,
        exit_code: Option<i32>,
        elapsed_ms: u64,
    },
    /// Interactive shell in the companion pane exited.
    ShellFinished,
}

pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> io::Result<()> {
    let payload =
        toml::to_string(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let bytes = payload.as_bytes();
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "IPC frame exceeds maximum size",
        ));
    }
    let len = (bytes.len() as u32).to_be_bytes();
    writer.write_all(&len)?;
    writer.write_all(bytes)?;
    writer.flush()
}

pub fn read_frame<R: Read, T: for<'de> Deserialize<'de>>(reader: &mut R) -> io::Result<T> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid IPC frame length: {len}"),
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let text = String::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    toml::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn command_and_event_frames_roundtrip() {
        let cmds = vec![
            PaneCommand::HelloAck {
                return_focus_direction: "left".into(),
            },
            PaneCommand::View {
                path: r"C:\作業\README.md".into(),
            },
            PaneCommand::Scroll {
                delta_y: 3,
                delta_x: 0,
                toggle_preview: true,
            },
            PaneCommand::Edit {
                app_name: "Neovim".into(),
                exe: "nvim.exe".into(),
                args: vec![r"C:\work\main.rs".into()],
                working_dir: r"C:\work".into(),
                return_focus_direction: Some("left".into()),
            },
            PaneCommand::RunScript {
                title: "deploy.ps1".into(),
                exe: "pwsh.exe".into(),
                args: vec!["-File".into(), "deploy.ps1".into()],
                working_dir: r"C:\work".into(),
            },
            PaneCommand::Cancel,
            PaneCommand::Shutdown,
        ];

        let mut buf = Vec::new();
        for c in &cmds {
            write_frame(&mut buf, c).unwrap();
        }
        let mut cursor = Cursor::new(buf);
        for expected in &cmds {
            let decoded: PaneCommand = read_frame(&mut cursor).unwrap();
            assert_eq!(&decoded, expected);
        }

        let ev = PaneEvent::ScriptFinished {
            title: "build.bat".into(),
            exit_code: Some(0),
            elapsed_ms: 1420,
        };
        let mut ev_buf = Vec::new();
        write_frame(&mut ev_buf, &ev).unwrap();
        let decoded_ev: PaneEvent = read_frame(&mut Cursor::new(ev_buf)).unwrap();
        assert_eq!(decoded_ev, ev);
    }
}
