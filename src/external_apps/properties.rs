//! Single-item file/folder Properties launcher:
//! - Windows native Properties dialog (`SHObjectProperties`) run in a detached
//!   `tuif.exe --shell-props <path>` helper process so closing `tuif` does not close the dialog.
//! - Custom external tool argument expansion (`{path}`, `{dir}`).

#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{expand_arg, LaunchTarget};

/// Strips a Windows verbatim prefix (`\\?\` / `\\?\UNC\`) when safe so Shell APIs accept the path.
pub fn normalize_shell_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(stripped);
    }
    path.to_path_buf()
}

/// Expands `custom_args` templates against `target` using `{path}` and `{dir}`.
pub fn build_custom_properties_args(
    templates: &[String],
    target: &LaunchTarget,
) -> Result<Vec<String>, String> {
    templates.iter().map(|t| expand_arg(t, target)).collect()
}

/// Spawns a detached `tuif --shell-props <path>` helper process to show the native Properties dialog.
#[cfg(windows)]
pub fn spawn_shell_properties_dialog(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    let exe =
        std::env::current_exe().map_err(|e| format!("Failed to locate tuif executable: {e}"))?;
    let normalized = normalize_shell_path(path);

    Command::new(&exe)
        .arg("--shell-props")
        .arg(&normalized)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch Windows Properties helper: {e}"))
}

#[cfg(not(windows))]
pub fn spawn_shell_properties_dialog(path: &Path) -> Result<(), String> {
    let _ = path;
    Err("Windows native Properties dialog is only available on Windows".to_string())
}

/// Runs inside the detached `tuif --shell-props <path>` helper process.
/// Initializes STA COM, invokes `SHObjectProperties`, and pumps Win32 messages until the
/// Properties dialog (and any child dialogs such as Security/Advanced) created by this process close.
#[cfg(windows)]
pub fn run_shell_properties_blocking(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{SHObjectProperties, SHOP_FILEPATH};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PeekMessageW,
        TranslateMessage, MSG, PM_REMOVE,
    };

    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    let normalized = normalize_shell_path(path);
    if !normalized.exists() {
        return Err(format!("Path does not exist: {}", normalized.display()));
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if hr.is_err() {
        return Err(format!("CoInitializeEx failed: {hr:?}"));
    }
    let _com_guard = ComGuard;

    let path_w: Vec<u16> = normalized
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let ok = unsafe {
        SHObjectProperties(
            Some(HWND::default()),
            SHOP_FILEPATH,
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
        )
    };
    if !ok.as_bool() {
        return Err(format!(
            "SHObjectProperties failed for '{}'",
            normalized.display()
        ));
    }

    let my_pid = std::process::id();
    let has_visible_window = || -> bool {
        struct SearchState {
            pid: u32,
            found: bool,
        }
        unsafe extern "system" fn enum_cb(
            hwnd: windows_sys::Win32::Foundation::HWND,
            lparam: windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::core::BOOL {
            let state = &mut *(lparam as *mut SearchState);
            let mut win_pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut win_pid);
            if win_pid == state.pid && IsWindowVisible(hwnd) != 0 {
                state.found = true;
                return 0; // stop enumeration
            }
            1
        }
        let mut state = SearchState {
            pid: my_pid,
            found: false,
        };
        unsafe {
            EnumWindows(
                Some(enum_cb),
                (&mut state as *mut SearchState) as windows_sys::Win32::Foundation::LPARAM,
            );
        }
        state.found
    };

    // Wait for the modeless property sheet window to appear, then keep the helper alive
    // until all visible windows belonging to this process are closed.
    let started = Instant::now();
    let appear_timeout = Duration::from_secs(5);
    let mut seen_window = false;

    loop {
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if has_visible_window() {
            seen_window = true;
        } else if seen_window || started.elapsed() >= appear_timeout {
            break;
        }

        std::thread::sleep(Duration::from_millis(50));
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn run_shell_properties_blocking(path: &Path) -> Result<(), String> {
    let _ = path;
    Err("Windows native Properties dialog is only available on Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_shell_path_strips_verbatim_prefixes() {
        assert_eq!(
            normalize_shell_path(Path::new(r"\\?\C:\Users\demo\file.txt")),
            PathBuf::from(r"C:\Users\demo\file.txt")
        );
        assert_eq!(
            normalize_shell_path(Path::new(r"\\?\UNC\server\share\doc.txt")),
            PathBuf::from(r"\\server\share\doc.txt")
        );
        assert_eq!(
            normalize_shell_path(Path::new(r"C:\Users\demo\file.txt")),
            PathBuf::from(r"C:\Users\demo\file.txt")
        );
    }

    #[test]
    fn build_custom_properties_args_expands_placeholders() {
        let target = LaunchTarget::from_entry(
            Path::new(r"C:\work\notes.txt"),
            false,
            Path::new(r"C:\work"),
        );
        let templates = vec![
            "--file".to_string(),
            "{path}".to_string(),
            "--dir={dir}".to_string(),
        ];
        let expanded = build_custom_properties_args(&templates, &target).unwrap();
        assert_eq!(
            expanded,
            vec![
                "--file".to_string(),
                r"C:\work\notes.txt".to_string(),
                r"--dir=C:\work".to_string(),
            ]
        );
    }

    #[test]
    fn build_custom_properties_args_rejects_unknown_placeholder() {
        let target = LaunchTarget::from_entry(
            Path::new(r"C:\work\notes.txt"),
            false,
            Path::new(r"C:\work"),
        );
        let templates = vec!["{unknown}".to_string()];
        assert!(build_custom_properties_args(&templates, &target).is_err());
    }
}
