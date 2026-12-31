//! Windows Terminal (`wt.exe`) integration helpers and active-session discovery
//! so `tuif --pane` (`tfp`) can attach to an existing `tuif` instance with zero flags.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::config::config_toml::PaneDirection;
use crate::external_apps::resolve_executable;

/// Active companion-host metadata persisted under `%LOCALAPPDATA%\tuif\pane_session.toml`
/// so `tuif --pane` (`tfp`) can discover the listening `tuif` host automatically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneSessionInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub wt_session: Option<String>,
    pub return_focus_direction: String,
}

/// Returns `true` when running inside Windows Terminal (`WT_SESSION` is set).
pub fn is_windows_terminal() -> bool {
    env::var_os("WT_SESSION").is_some()
}

/// Resolves `wt.exe` from `PATH` or `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`.
pub fn resolve_wt_executable() -> Option<PathBuf> {
    if let Some(exe) = resolve_executable("wt.exe") {
        return Some(exe);
    }
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        let candidate = Path::new(&local_app_data)
            .join("Microsoft")
            .join("WindowsApps")
            .join("wt.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolves the split orientation (`true` = vertical left/right, `false` = horizontal top/bottom).
pub fn is_vertical_split(
    direction: PaneDirection,
    term_width: u16,
    min_auto_split_width: u16,
) -> bool {
    match direction {
        PaneDirection::Vertical => true,
        PaneDirection::Horizontal => false,
        PaneDirection::Auto => term_width >= min_auto_split_width,
    }
}

/// Returns `(focus_companion_dir, focus_host_dir)` for `wt.exe move-focus`.
pub fn focus_directions(vertical: bool) -> (&'static str, &'static str) {
    if vertical {
        ("right", "left")
    } else {
        ("down", "up")
    }
}

/// Spawns a new split pane inside the current Windows Terminal window (`-w 0`)
/// running `tuif --pane-worker <port>:<token>`.
pub fn spawn_wt_split_pane(
    tuif_exe: &Path,
    port: u16,
    token: &str,
    vertical: bool,
    size_percent: u16,
) -> Result<(), String> {
    let wt_exe = resolve_wt_executable()
        .ok_or_else(|| "Windows Terminal (wt.exe) was not found".to_string())?;
    let split_flag = if vertical { "-V" } else { "-H" };
    let size_fraction = format!("{:.2}", f64::from(size_percent.clamp(20, 80)) / 100.0);
    let endpoint = format!("{port}:{token}");

    let mut cmd = Command::new(&wt_exe);
    cmd.args([
        "-w",
        "0",
        "split-pane",
        split_flag,
        "--size",
        &size_fraction,
    ]);
    if let Ok(profile_id) = env::var("WT_PROFILE_ID") {
        let trimmed = profile_id.trim();
        if !trimmed.is_empty() {
            cmd.args(["-p", trimmed]);
        }
    }
    cmd.arg("--")
        .arg(tuif_exe)
        .args(["--pane-worker", &endpoint])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to spawn Windows Terminal split pane: {e}"))
}

/// Moves Windows Terminal pane focus (`left`, `right`, `up`, `down`) asynchronously.
pub fn wt_move_focus(direction: &str) {
    let Some(wt_exe) = resolve_wt_executable() else {
        return;
    };
    let _ = Command::new(wt_exe)
        .args(["-w", "0", "move-focus", direction])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Path to the active-session discovery file (`%LOCALAPPDATA%\tuif\pane_session.toml` or temp fallback).
pub fn session_file_path() -> PathBuf {
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        PathBuf::from(local_app_data)
            .join("tuif")
            .join("pane_session.toml")
    } else {
        env::temp_dir().join("tuif-pane-session.toml")
    }
}

pub fn write_session_file(info: &PaneSessionInfo) {
    let path = session_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = toml::to_string(info) {
        let _ = fs::write(path, text);
    }
}

pub fn read_session_file() -> Option<PaneSessionInfo> {
    let text = fs::read_to_string(session_file_path()).ok()?;
    toml::from_str(&text).ok()
}

pub fn remove_session_file_if_owned(pid: u32) {
    if let Some(info) = read_session_file() {
        if info.pid == pid {
            let _ = fs::remove_file(session_file_path());
        }
    }
}

/// Generates a 128-bit random hex session token without extra crates.
pub fn generate_session_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = u128::from(std::process::id());
    let h1 = {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(now ^ pid);
        h.finish()
    };
    let h2 = {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(h1);
        h.write_u128(now.rotate_left(37));
        h.finish()
    };
    format!("{h1:016x}{h2:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_and_focus_helpers_work() {
        assert!(is_vertical_split(PaneDirection::Vertical, 80, 120));
        assert!(!is_vertical_split(PaneDirection::Horizontal, 200, 120));
        assert!(is_vertical_split(PaneDirection::Auto, 120, 120));
        assert!(!is_vertical_split(PaneDirection::Auto, 119, 120));

        assert_eq!(focus_directions(true), ("right", "left"));
        assert_eq!(focus_directions(false), ("down", "up"));
    }

    #[test]
    fn session_token_is_32_hex_chars_and_unique() {
        let t1 = generate_session_token();
        let t2 = generate_session_token();
        assert_eq!(t1.len(), 32);
        assert!(t1.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(t1, t2);
    }
}
