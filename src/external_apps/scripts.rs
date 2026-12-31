//! Script detection, command construction, and UAC launching.

use std::env;
use std::path::{Path, PathBuf};

use super::resolve_executable;

/// Supported script types that can be executed directly from `tuif`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    /// PowerShell script (`.ps1`).
    PowerShell,
    /// Windows batch script (`.bat`, `.cmd`).
    Batch,
    /// Python script (`.py`).
    Python,
}

/// Detects whether `path` has a runnable script extension (`.ps1`, `.bat`, `.cmd`, `.py`).
pub fn detect_script_kind(path: &Path) -> Option<ScriptKind> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("ps1") {
        Some(ScriptKind::PowerShell)
    } else if ext.eq_ignore_ascii_case("bat") || ext.eq_ignore_ascii_case("cmd") {
        Some(ScriptKind::Batch)
    } else if ext.eq_ignore_ascii_case("py") {
        Some(ScriptKind::Python)
    } else {
        None
    }
}

/// Returns `true` when `path` has a runnable script extension (`.ps1`, `.bat`, `.cmd`, `.py`).
pub fn is_runnable_script(path: &Path) -> bool {
    detect_script_kind(path).is_some()
}

/// Resolves PowerShell executable, preferring PowerShell 7 (`pwsh.exe`) over Windows PowerShell (`powershell.exe`).
pub fn resolve_powershell_executable() -> Option<PathBuf> {
    if let Some(exe) = resolve_executable("pwsh.exe") {
        return Some(exe);
    }
    if let Some(exe) = resolve_executable("powershell.exe") {
        return Some(exe);
    }
    let fallback = PathBuf::from(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    if fallback.is_file() {
        Some(fallback)
    } else {
        None
    }
}

/// Resolves `cmd.exe` from `COMSPEC`, `PATH`, or the standard System32 location.
pub fn resolve_cmd_executable() -> PathBuf {
    if let Some(comspec) = env::var_os("COMSPEC") {
        let p = PathBuf::from(comspec);
        if p.is_file() {
            return p;
        }
    }
    if let Some(exe) = resolve_executable("cmd.exe") {
        return exe;
    }
    PathBuf::from(r"C:\Windows\System32\cmd.exe")
}

fn resolve_python_command_with(
    mut resolve: impl FnMut(&str) -> Option<PathBuf>,
) -> Result<(PathBuf, Vec<String>), String> {
    // Respect the active virtual environment before falling back to the Windows
    // Python launcher. Resolve before elevation so UAC cannot select a different
    // executable from its own PATH.
    if let Some(exe) = resolve("python.exe") {
        return Ok((exe, Vec::new()));
    }
    if let Some(exe) = resolve("py.exe") {
        return Ok((exe, vec!["-3".to_string()]));
    }
    Err("Python was not found. Add python.exe or py.exe to PATH to run .py scripts".to_string())
}

/// Builds `(exe, args, working_dir)` for running a supported script
/// inline in the current terminal as the standard (non-admin) user.
pub fn build_script_user_command(path: &Path) -> Result<(PathBuf, Vec<String>, PathBuf), String> {
    let kind = detect_script_kind(path).ok_or_else(|| {
        format!(
            "Not a runnable script (.ps1, .bat, .cmd, .py): {}",
            path.display()
        )
    })?;
    let working_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let script_str = path.to_string_lossy().into_owned();

    match kind {
        ScriptKind::PowerShell => {
            let exe = resolve_powershell_executable().ok_or_else(|| {
                "Neither pwsh.exe nor powershell.exe was found on this system".to_string()
            })?;
            let args = vec![
                "-NoProfile".to_string(),
                "-ExecutionPolicy".to_string(),
                "Bypass".to_string(),
                "-File".to_string(),
                script_str,
            ];
            Ok((exe, args, working_dir))
        }
        ScriptKind::Batch => {
            let exe = resolve_cmd_executable();
            // `call` as the first token after `/C` prevents cmd.exe from stripping quotes around
            // paths containing spaces or special characters such as `&`.
            let args = vec!["/C".to_string(), "call".to_string(), script_str];
            Ok((exe, args, working_dir))
        }
        ScriptKind::Python => {
            if !crate::shared::abs_path::is_absolute_path_buf(path) {
                return Err("Python script path must be absolute".to_string());
            }
            let (exe, mut args) = resolve_python_command_with(resolve_executable)?;
            args.push(script_str);
            Ok((exe, args, working_dir))
        }
    }
}

fn escape_ps_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

/// Builds `(exe, lpParameters, working_dir)` for running a supported script
/// in a newly elevated (Administrator / UAC) console window that pauses before closing.
pub fn build_elevated_script_params(path: &Path) -> Result<(PathBuf, String, PathBuf), String> {
    let kind = detect_script_kind(path).ok_or_else(|| {
        format!(
            "Not a runnable script (.ps1, .bat, .cmd, .py): {}",
            path.display()
        )
    })?;
    let working_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let script_str = path.to_string_lossy();
    let dir_str = working_dir.to_string_lossy();

    match kind {
        ScriptKind::PowerShell => {
            let exe = resolve_powershell_executable().ok_or_else(|| {
                "Neither pwsh.exe nor powershell.exe was found on this system".to_string()
            })?;
            // UAC elevation often resets the initial working directory to System32, so
            // explicitly `Set-Location` to the script's directory and pause before exiting.
            let ps_dir = escape_ps_single_quoted(&dir_str);
            let ps_script = escape_ps_single_quoted(&script_str);
            let params = format!(
                "-NoProfile -ExecutionPolicy Bypass -Command \"Set-Location -LiteralPath '{ps_dir}'; try {{ & '{ps_script}' }} finally {{ Write-Host ''; Read-Host 'Press Enter to close' }}\""
            );
            Ok((exe, params, working_dir))
        }
        ScriptKind::Batch => {
            let exe = resolve_cmd_executable();
            // Explicitly `cd /d` to the script folder, `call` the script so control returns
            // afterward, then `pause` so the user can inspect output before the window closes.
            let params =
                format!("/C \"cd /d \"{dir_str}\" & call \"{script_str}\" & echo. & pause\"");
            Ok((exe, params, working_dir))
        }
        ScriptKind::Python => {
            let (python, args, _) = build_script_user_command(path)?;
            let shell = resolve_powershell_executable().ok_or_else(|| {
                "Neither pwsh.exe nor powershell.exe was found on this system".to_string()
            })?;
            let invocation = std::iter::once(python.to_string_lossy().into_owned())
                .chain(args)
                .map(|arg| format!("'{}'", escape_ps_single_quoted(&arg)))
                .collect::<Vec<_>>()
                .join(" ");
            let ps_dir = escape_ps_single_quoted(&dir_str);
            // The shell provides the same visible console and pause as .ps1.
            // Paths are literal arguments, never interpolated into shell code.
            let params = format!(
                "-NoProfile -ExecutionPolicy Bypass -Command \"Set-Location -LiteralPath '{ps_dir}'; $scriptExitCode = 1; try {{ & {invocation}; $scriptExitCode = $LASTEXITCODE; Write-Host ('Process exited with code ' + $scriptExitCode) }} finally {{ Write-Host ''; Read-Host 'Press Enter to close' | Out-Null }}; exit $scriptExitCode\""
            );
            Ok((shell, params, working_dir))
        }
    }
}

/// Runs a supported script with Administrator privileges (UAC prompt)
/// in a new elevated console window.
#[cfg(windows)]
pub fn run_script_as_admin(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    const SE_ERR_ACCESSDENIED: isize = 5;

    let (exe, params, working_dir) = build_elevated_script_params(path)?;

    let to_wide =
        |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain(std::iter::once(0)).collect() };
    let verb_w = to_wide(std::ffi::OsStr::new("runas"));
    let file_w = to_wide(exe.as_os_str());
    let params_w = to_wide(std::ffi::OsStr::new(&params));
    let dir_w = to_wide(working_dir.as_os_str());

    // SAFETY: all string pointers are valid NUL-terminated UTF-16 buffers that outlive the call.
    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            params_w.as_ptr(),
            dir_w.as_ptr(),
            SW_SHOWNORMAL,
        )
    } as isize;

    if ret > 32 {
        return Ok(());
    }
    if ret == SE_ERR_ACCESSDENIED {
        return Err("Administrator elevation cancelled or denied (UAC)".to_string());
    }
    Err(format!(
        "Failed to run '{}' as Administrator (ShellExecute error {ret})",
        path.display()
    ))
}

#[cfg(not(windows))]
pub fn run_script_as_admin(path: &Path) -> Result<(), String> {
    let _ = path;
    Err("Running scripts as Administrator (UAC) is only supported on Windows".to_string())
}

#[cfg(test)]
#[path = "scripts_tests.rs"]
mod tests;
