//! External high-speed transfer backends (`robocopy.exe`, `FastCopy` / `fcp.exe`)
//! and `TransferBackend::Auto` workload dispatcher.
//!
//! All backends still pass through `tuif`'s preflight safety checks (`R-24`),
//! same-entity guards (`R-25`), and top-level conflict resolution before spawning
//! any external tool.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tempfile::NamedTempFile;

use crate::config::config_toml::{ExternalTransferTool, TransferBackend, TransferConfig};
use crate::external_apps::resolve_executable;
use crate::fs_ops::fast_copy::{run_native_fast_batch, FastTransferMode, FastTransferProgress};
use crate::fs_ops::preflight;
use crate::fs_ops::transfer::{preflight_error_code, ConflictResolution, Failure, OpSummary};
use crate::shared::identity::same_entity;

/// Result of dispatching a local-to-local transfer through the configured backend.
pub struct DispatchResult {
    pub summary: OpSummary,
    pub backend_used: &'static str,
    pub note: Option<String>,
}

/// Returns `true` when `robocopy.exe`'s bitmask exit code indicates success (`0..=7`).
/// Exit codes `>= 8` indicate copy errors or fatal errors.
pub fn robocopy_exit_is_success(code: i32) -> bool {
    (0..8).contains(&code)
}

/// Resolves Windows built-in `robocopy.exe`.
pub fn resolve_robocopy_executable() -> Option<PathBuf> {
    let sys32 = PathBuf::from(r"C:\Windows\System32\robocopy.exe");
    if sys32.is_file() {
        return Some(sys32);
    }
    resolve_executable("robocopy.exe")
}

/// Resolves FastCopy executable (`fcp.exe` CLI preferred, else `FastCopy.exe`).
/// Returns `(exe_path, is_fcp_cli)`.
pub fn resolve_fastcopy_executable(configured: Option<&str>) -> Option<(PathBuf, bool)> {
    let classify = |p: PathBuf| -> (PathBuf, bool) {
        let is_fcp = p
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("fcp"))
            .unwrap_or(false);
        (p, is_fcp)
    };

    if let Some(raw) = configured {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(classify(p));
            }
            if let Some(resolved) = resolve_executable(trimmed) {
                return Some(classify(resolved));
            }
        }
    }

    if let Some(exe) = resolve_executable("fcp.exe") {
        return Some((exe, true));
    }
    if let Some(exe) = resolve_executable("FastCopy.exe") {
        return Some((exe, false));
    }

    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\FastCopy\fcp.exe"),
        PathBuf::from(r"C:\Program Files\FastCopy\FastCopy.exe"),
        PathBuf::from(r"C:\Program Files (x86)\FastCopy\fcp.exe"),
        PathBuf::from(r"C:\Program Files (x86)\FastCopy\FastCopy.exe"),
    ];
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let base = Path::new(&local_app_data);
        candidates.push(base.join("Programs").join("FastCopy").join("fcp.exe"));
        candidates.push(base.join("Programs").join("FastCopy").join("FastCopy.exe"));
        candidates.push(base.join("FastCopy").join("fcp.exe"));
        candidates.push(base.join("FastCopy").join("FastCopy.exe"));
    }
    candidates.into_iter().find(|p| p.is_file()).map(classify)
}

/// Checks if two Windows paths share the same drive/root prefix (so `Move` is an instant O(1) rename).
fn shares_drive_root(a: &Path, b: &Path) -> bool {
    use std::path::Component;
    matches!(
        (a.components().next(), b.components().next()),
        (Some(Component::Prefix(pa)), Some(Component::Prefix(pb)))
            if pa.as_os_str().eq_ignore_ascii_case(pb.as_os_str())
    )
}

/// Quickly estimates whether `items` exceed the `TransferBackend::Auto` thresholds,
/// stopping early as soon as either threshold is crossed.
pub fn exceeds_auto_threshold(
    items: &[PathBuf],
    max_files: usize,
    max_bytes: u64,
    cancel_flag: &AtomicBool,
) -> bool {
    let mut files: usize = 0;
    let mut bytes: u64 = 0;
    let mut stack: Vec<PathBuf> = items.to_vec();

    while let Some(path) = stack.pop() {
        if cancel_flag.load(Ordering::Relaxed) {
            return false;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if let Ok(rd) = fs::read_dir(&path) {
                for entry in rd.flatten() {
                    stack.push(entry.path());
                }
            }
        } else {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
            if files >= max_files || bytes >= max_bytes {
                return true;
            }
        }
    }
    false
}

/// Dispatches a local copy/move batch according to `config.backend` (`auto`, `native`, `robocopy`, `fastcopy`).
pub fn dispatch_local_transfer<R, P>(
    mode: FastTransferMode,
    items: &[PathBuf],
    destination: &Path,
    config: &TransferConfig,
    resolver: R,
    cancel_flag: &Arc<AtomicBool>,
    on_progress: P,
) -> DispatchResult
where
    R: FnMut(&Path) -> ConflictResolution,
    P: Fn(FastTransferProgress) + Sync,
{
    let effective = match config.backend {
        TransferBackend::Native => TransferBackend::Native,
        TransferBackend::Robocopy => TransferBackend::Robocopy,
        TransferBackend::FastCopy => TransferBackend::FastCopy,
        TransferBackend::Auto => {
            // Same-volume Move without directory merges is instant O(1) rename in native mode.
            let all_same_drive_move = mode == FastTransferMode::Move
                && items.iter().all(|p| {
                    shares_drive_root(p, destination)
                        && !p
                            .file_name()
                            .map(|n| destination.join(n).is_dir())
                            .unwrap_or(false)
                });
            if all_same_drive_move {
                TransferBackend::Native
            } else {
                let threshold_bytes = config.auto_threshold_mb.saturating_mul(1024 * 1024);
                if exceeds_auto_threshold(
                    items,
                    config.auto_threshold_files,
                    threshold_bytes,
                    cancel_flag,
                ) {
                    match config.auto_external_backend {
                        ExternalTransferTool::Robocopy => TransferBackend::Robocopy,
                        ExternalTransferTool::FastCopy => TransferBackend::FastCopy,
                    }
                } else {
                    TransferBackend::Native
                }
            }
        }
    };

    match effective {
        TransferBackend::Native | TransferBackend::Auto => {
            let summary = run_native_fast_batch(
                mode,
                items,
                destination,
                config,
                resolver,
                cancel_flag,
                on_progress,
            );
            DispatchResult {
                summary,
                backend_used: "native",
                note: None,
            }
        }
        TransferBackend::Robocopy => {
            if let Some(robo_exe) = resolve_robocopy_executable() {
                let summary = run_robocopy_batch(
                    &robo_exe,
                    mode,
                    items,
                    destination,
                    config,
                    resolver,
                    cancel_flag,
                    on_progress,
                );
                DispatchResult {
                    summary,
                    backend_used: "robocopy",
                    note: None,
                }
            } else {
                let summary = run_native_fast_batch(
                    mode,
                    items,
                    destination,
                    config,
                    resolver,
                    cancel_flag,
                    on_progress,
                );
                DispatchResult {
                    summary,
                    backend_used: "native",
                    note: Some("robocopy.exe not found; fell back to native".to_string()),
                }
            }
        }
        TransferBackend::FastCopy => {
            if let Some((fc_exe, is_fcp)) =
                resolve_fastcopy_executable(config.fastcopy_path.as_deref())
            {
                let summary = run_fastcopy_batch(
                    &fc_exe,
                    is_fcp,
                    mode,
                    items,
                    destination,
                    resolver,
                    cancel_flag,
                    on_progress,
                );
                DispatchResult {
                    summary,
                    backend_used: "fastcopy",
                    note: None,
                }
            } else {
                let summary = run_native_fast_batch(
                    mode,
                    items,
                    destination,
                    config,
                    resolver,
                    cancel_flag,
                    on_progress,
                );
                DispatchResult {
                    summary,
                    backend_used: "native",
                    note: Some("FastCopy not found; fell back to native".to_string()),
                }
            }
        }
    }
}

struct PreparedExternalItem {
    path: PathBuf,
    is_dir: bool,
    overwrite: bool,
}

fn prepare_external_items<R>(
    items: &[PathBuf],
    destination: &Path,
    mut resolver: R,
    cancel_flag: &AtomicBool,
    summary: &mut OpSummary,
) -> Vec<PreparedExternalItem>
where
    R: FnMut(&Path) -> ConflictResolution,
{
    let mut ready = Vec::new();
    for item in items {
        if cancel_flag.load(Ordering::Relaxed) {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "canceled".to_string(),
                message: "canceled by user".to_string(),
            });
            continue;
        }
        let Some(name) = item.file_name() else {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "invalid_path".to_string(),
                message: "invalid source path".to_string(),
            });
            continue;
        };
        let target = destination.join(name);
        let target_exists = fs::symlink_metadata(&target).is_ok();
        if target_exists && same_entity(item, &target) == Some(true) {
            summary.skipped += 1;
            continue;
        }
        let res = resolver(item);
        if target_exists && matches!(res, ConflictResolution::Skip) {
            summary.skipped += 1;
            continue;
        }
        if target_exists && matches!(res, ConflictResolution::Reject) {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "conflict".to_string(),
                message: "destination already exists".to_string(),
            });
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(item) else {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "not_found".to_string(),
                message: "source not found".to_string(),
            });
            continue;
        };
        if meta.file_type().is_symlink() {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "io_error".to_string(),
                message: "copying links is not supported; source preserved".to_string(),
            });
            continue;
        }
        ready.push(PreparedExternalItem {
            path: item.clone(),
            is_dir: meta.is_dir(),
            overwrite: !target_exists || matches!(res, ConflictResolution::Overwrite),
        });
    }
    ready
}

/// Builds `robocopy.exe` argument list for a directory transfer.
pub fn build_robocopy_dir_args(
    src_dir: &Path,
    dst_dir: &Path,
    mode: FastTransferMode,
    threads: usize,
    use_unbuffered: bool,
    overwrite: bool,
) -> Vec<String> {
    let mut args = vec![
        src_dir.to_string_lossy().into_owned(),
        dst_dir.to_string_lossy().into_owned(),
        "/E".to_string(),
        format!("/MT:{}", threads.clamp(1, 32)),
        "/R:1".to_string(),
        "/W:1".to_string(),
        "/XJ".to_string(),
        "/COPY:DAT".to_string(),
        "/DCOPY:T".to_string(),
        "/NP".to_string(),
        "/NJH".to_string(),
        "/NJS".to_string(),
    ];
    if use_unbuffered {
        args.push("/J".to_string());
    }
    if !overwrite {
        args.push("/XC".to_string());
        args.push("/XN".to_string());
        args.push("/XO".to_string());
    }
    if mode == FastTransferMode::Move {
        args.push("/MOVE".to_string());
    }
    args
}

/// Builds `robocopy.exe` argument list for one or more files in the same parent directory.
pub fn build_robocopy_files_args(
    src_parent: &Path,
    dst_dir: &Path,
    file_names: &[String],
    mode: FastTransferMode,
    threads: usize,
    use_unbuffered: bool,
    overwrite: bool,
) -> Vec<String> {
    let mut args = vec![
        src_parent.to_string_lossy().into_owned(),
        dst_dir.to_string_lossy().into_owned(),
    ];
    args.extend(file_names.iter().cloned());
    args.extend([
        format!("/MT:{}", threads.clamp(1, 32)),
        "/R:1".to_string(),
        "/W:1".to_string(),
        "/COPY:DAT".to_string(),
        "/NP".to_string(),
        "/NJH".to_string(),
        "/NJS".to_string(),
    ]);
    if use_unbuffered {
        args.push("/J".to_string());
    }
    if !overwrite {
        args.push("/XC".to_string());
        args.push("/XN".to_string());
        args.push("/XO".to_string());
    }
    if mode == FastTransferMode::Move {
        args.push("/MOV".to_string());
    }
    args
}

#[allow(clippy::too_many_arguments)]
fn run_robocopy_batch<R, P>(
    robo_exe: &Path,
    mode: FastTransferMode,
    items: &[PathBuf],
    destination: &Path,
    config: &TransferConfig,
    resolver: R,
    cancel_flag: &Arc<AtomicBool>,
    on_progress: P,
) -> OpSummary
where
    R: FnMut(&Path) -> ConflictResolution,
    P: Fn(FastTransferProgress) + Sync,
{
    let mut summary = OpSummary {
        total: items.len() as u32,
        ..Default::default()
    };
    if let Err(err) = preflight::preflight_transfer(items, destination) {
        let code = preflight_error_code(err);
        for item in items {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: code.to_string(),
                message: format!("{err:?}"),
            });
        }
        return summary;
    }

    let prepared = prepare_external_items(items, destination, resolver, cancel_flag, &mut summary);
    let total_ready = prepared.len();
    let mut done_items = 0usize;
    let use_unbuffered = config.unbuffered_threshold_mb > 0;

    // Group sibling files by (parent, overwrite) so robocopy handles them in one call.
    let mut file_groups: BTreeMap<(PathBuf, bool), Vec<PathBuf>> = BTreeMap::new();
    let mut dir_items: Vec<PreparedExternalItem> = Vec::new();
    for item in prepared {
        if item.is_dir {
            dir_items.push(item);
        } else if let Some(parent) = item.path.parent() {
            file_groups
                .entry((parent.to_path_buf(), item.overwrite))
                .or_default()
                .push(item.path);
        }
    }

    for dir_item in dir_items {
        if cancel_flag.load(Ordering::Relaxed) {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: dir_item.path,
                code: "canceled".to_string(),
                message: "canceled by user".to_string(),
            });
            continue;
        }
        let name = dir_item
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target_dir = destination.join(&name);
        let args = build_robocopy_dir_args(
            &dir_item.path,
            &target_dir,
            mode,
            config.threads,
            use_unbuffered,
            dir_item.overwrite,
        );
        match run_cancellable_external(
            robo_exe,
            &args,
            "robocopy",
            done_items,
            total_ready,
            &name,
            cancel_flag,
            &on_progress,
        ) {
            Ok(code) if robocopy_exit_is_success(code) => {
                summary.ok += 1;
                done_items += 1;
            }
            Ok(code) => {
                summary.failed += 1;
                summary.failures.push(Failure {
                    path: dir_item.path,
                    code: "io_error".to_string(),
                    message: format!("robocopy exited with error code {code}"),
                });
            }
            Err((code, msg)) => {
                summary.failed += 1;
                summary.failures.push(Failure {
                    path: dir_item.path,
                    code: code.to_string(),
                    message: msg,
                });
            }
        }
    }

    for ((parent, overwrite), paths) in file_groups {
        if cancel_flag.load(Ordering::Relaxed) {
            for p in paths {
                summary.failed += 1;
                summary.failures.push(Failure {
                    path: p,
                    code: "canceled".to_string(),
                    message: "canceled by user".to_string(),
                });
            }
            continue;
        }
        let names: Vec<String> = paths
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        let display = names.first().cloned().unwrap_or_default();
        let args = build_robocopy_files_args(
            &parent,
            destination,
            &names,
            mode,
            config.threads,
            use_unbuffered,
            overwrite,
        );
        match run_cancellable_external(
            robo_exe,
            &args,
            "robocopy",
            done_items,
            total_ready,
            &display,
            cancel_flag,
            &on_progress,
        ) {
            Ok(code) if robocopy_exit_is_success(code) => {
                summary.ok += paths.len() as u32;
                done_items += paths.len();
            }
            Ok(code) => {
                for p in paths {
                    summary.failed += 1;
                    summary.failures.push(Failure {
                        path: p,
                        code: "io_error".to_string(),
                        message: format!("robocopy exited with error code {code}"),
                    });
                }
            }
            Err((code, msg)) => {
                for p in paths {
                    summary.failed += 1;
                    summary.failures.push(Failure {
                        path: p,
                        code: code.to_string(),
                        message: msg.clone(),
                    });
                }
            }
        }
    }

    summary
}

/// Writes UTF-16LE (with BOM) path list for FastCopy's `/srcfile_w=...` option.
pub fn write_fastcopy_srcfile(paths: &[PathBuf]) -> std::io::Result<NamedTempFile> {
    let mut temp = NamedTempFile::new()?;
    let mut bytes: Vec<u8> = vec![0xFF, 0xFE]; // UTF-16LE BOM
    for p in paths {
        let line = format!("{}\r\n", p.to_string_lossy());
        for unit in line.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    }
    temp.write_all(&bytes)?;
    temp.flush()?;
    Ok(temp)
}

/// Builds FastCopy (`fcp.exe` or `FastCopy.exe`) CLI arguments.
pub fn build_fastcopy_args(
    is_fcp_cli: bool,
    mode: FastTransferMode,
    overwrite: bool,
    src_list_path: &Path,
    dest_dir: &Path,
) -> Vec<String> {
    let cmd_flag = match (mode, overwrite) {
        (FastTransferMode::Move, _) => "/cmd=move",
        (FastTransferMode::Copy, true) => "/cmd=force_copy",
        (FastTransferMode::Copy, false) => "/cmd=noexist_only",
    };
    let mut args = vec![cmd_flag.to_string()];
    if !is_fcp_cli {
        args.push("/auto_close".to_string());
        args.push("/force_close".to_string());
        args.push("/no_ui".to_string());
    }
    args.push(format!("/srcfile_w={}", src_list_path.to_string_lossy()));
    args.push(format!("/to={}", dest_dir.to_string_lossy()));
    args
}

#[allow(clippy::too_many_arguments)]
fn run_fastcopy_batch<R, P>(
    fc_exe: &Path,
    is_fcp_cli: bool,
    mode: FastTransferMode,
    items: &[PathBuf],
    destination: &Path,
    resolver: R,
    cancel_flag: &Arc<AtomicBool>,
    on_progress: P,
) -> OpSummary
where
    R: FnMut(&Path) -> ConflictResolution,
    P: Fn(FastTransferProgress) + Sync,
{
    let mut summary = OpSummary {
        total: items.len() as u32,
        ..Default::default()
    };
    if let Err(err) = preflight::preflight_transfer(items, destination) {
        let code = preflight_error_code(err);
        for item in items {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: code.to_string(),
                message: format!("{err:?}"),
            });
        }
        return summary;
    }

    let prepared = prepare_external_items(items, destination, resolver, cancel_flag, &mut summary);
    if prepared.is_empty() {
        return summary;
    }

    let mut overwrite_paths = Vec::new();
    let mut noexist_paths = Vec::new();
    for item in prepared {
        if item.overwrite {
            overwrite_paths.push(item.path);
        } else {
            noexist_paths.push(item.path);
        }
    }

    let total_ready = overwrite_paths.len() + noexist_paths.len();
    let mut done_items = 0usize;

    for (overwrite, group) in [(true, overwrite_paths), (false, noexist_paths)] {
        if group.is_empty() {
            continue;
        }
        if cancel_flag.load(Ordering::Relaxed) {
            for p in group {
                summary.failed += 1;
                summary.failures.push(Failure {
                    path: p,
                    code: "canceled".to_string(),
                    message: "canceled by user".to_string(),
                });
            }
            continue;
        }
        let Ok(list_file) = write_fastcopy_srcfile(&group) else {
            for p in group {
                summary.failed += 1;
                summary.failures.push(Failure {
                    path: p,
                    code: "io_error".to_string(),
                    message: "failed to write FastCopy source list".to_string(),
                });
            }
            continue;
        };
        let display = group
            .first()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let args = build_fastcopy_args(is_fcp_cli, mode, overwrite, list_file.path(), destination);
        match run_cancellable_external(
            fc_exe,
            &args,
            "fastcopy",
            done_items,
            total_ready,
            &display,
            cancel_flag,
            &on_progress,
        ) {
            Ok(0) => {
                summary.ok += group.len() as u32;
                done_items += group.len();
            }
            Ok(code) => {
                for p in group {
                    summary.failed += 1;
                    summary.failures.push(Failure {
                        path: p,
                        code: "io_error".to_string(),
                        message: format!("FastCopy exited with code {code}"),
                    });
                }
            }
            Err((code, msg)) => {
                for p in group {
                    summary.failed += 1;
                    summary.failures.push(Failure {
                        path: p,
                        code: code.to_string(),
                        message: msg.clone(),
                    });
                }
            }
        }
    }

    summary
}

#[allow(clippy::too_many_arguments)]
fn run_cancellable_external<P>(
    exe: &Path,
    args: &[String],
    backend_label: &'static str,
    files_done_base: usize,
    files_total: usize,
    initial_file: &str,
    cancel_flag: &AtomicBool,
    on_progress: &P,
) -> Result<i32, (&'static str, String)>
where
    P: Fn(FastTransferProgress) + Sync,
{
    on_progress(FastTransferProgress {
        backend: backend_label,
        files_done: files_done_base,
        files_total,
        bytes_done: 0,
        bytes_total: 0,
        current_file: initial_file.to_string(),
    });

    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        (
            "io_error",
            format!("Failed to launch {}: {e}", exe.display()),
        )
    })?;

    let stdout = child.stdout.take();
    std::thread::scope(|s| {
        if let Some(out) = stdout {
            s.spawn(move || {
                let reader = BufReader::new(out);
                let mut seen = 0usize;
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    // Extract the trailing filename token when robocopy/fcp logs a copied entry.
                    let candidate = trimmed.rsplit('\t').next().unwrap_or(trimmed).trim();
                    if !candidate.is_empty() {
                        seen += 1;
                        let name = Path::new(candidate)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| candidate.to_string());
                        on_progress(FastTransferProgress {
                            backend: backend_label,
                            files_done: files_done_base + seen,
                            files_total: files_total.max(files_done_base + seen),
                            bytes_done: 0,
                            bytes_total: 0,
                            current_file: name,
                        });
                    }
                }
            });
        }

        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(("canceled", "canceled by user".to_string()));
            }
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status.code().unwrap_or(-1)),
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(e) => return Err(("io_error", format!("Wait failed: {e}"))),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robocopy_exit_code_bitmask_rules() {
        for code in 0..=7 {
            assert!(robocopy_exit_is_success(code), "code {code} is success");
        }
        for code in [8, 9, 12, 16, -1] {
            assert!(!robocopy_exit_is_success(code), "code {code} is failure");
        }
    }

    #[test]
    fn robocopy_and_fastcopy_arg_builders_format_flags_correctly() {
        let dir_args = build_robocopy_dir_args(
            Path::new(r"C:\src\proj"),
            Path::new(r"D:\dst\proj"),
            FastTransferMode::Move,
            16,
            true,
            false,
        );
        assert!(dir_args.contains(&"/E".to_string()));
        assert!(dir_args.contains(&"/MT:16".to_string()));
        assert!(dir_args.contains(&"/J".to_string()));
        assert!(dir_args.contains(&"/MOVE".to_string()));
        assert!(dir_args.contains(&"/XO".to_string()));

        let fc_args = build_fastcopy_args(
            false,
            FastTransferMode::Copy,
            true,
            Path::new(r"C:\temp\list.txt"),
            Path::new(r"D:\dst"),
        );
        assert!(fc_args.contains(&"/cmd=force_copy".to_string()));
        assert!(fc_args.contains(&"/no_ui".to_string()));
        assert!(fc_args.contains(&"/auto_close".to_string()));
        assert!(fc_args.contains(&r"/srcfile_w=C:\temp\list.txt".to_string()));
        assert!(fc_args.contains(&r"/to=D:\dst".to_string()));
    }

    #[test]
    fn fastcopy_srcfile_writes_utf16le_bom_and_japanese_paths() {
        let paths = vec![
            PathBuf::from(r"C:\作業\ファイル1.txt"),
            PathBuf::from(r"C:\work\with space\a.bin"),
        ];
        let tmp = write_fastcopy_srcfile(&paths).unwrap();
        let raw = fs::read(tmp.path()).unwrap();
        assert_eq!(&raw[0..2], &[0xFF, 0xFE]);
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        let decoded = String::from_utf16(&units).unwrap();
        assert!(decoded.contains(r"C:\作業\ファイル1.txt"));
        assert!(decoded.contains(r"C:\work\with space\a.bin"));
    }

    #[test]
    fn auto_threshold_scanner_triggers_on_file_count_and_size() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..5 {
            fs::write(tmp.path().join(format!("f{i}.bin")), vec![1u8; 1024]).unwrap();
        }
        let cancel = AtomicBool::new(false);
        assert!(exceeds_auto_threshold(
            &[tmp.path().to_path_buf()],
            5,
            10_000_000,
            &cancel
        ));
        assert!(!exceeds_auto_threshold(
            &[tmp.path().to_path_buf()],
            10,
            10_000_000,
            &cancel
        ));
        assert!(exceeds_auto_threshold(
            &[tmp.path().to_path_buf()],
            100,
            4096,
            &cancel
        ));
    }

    #[cfg(windows)]
    #[test]
    fn robocopy_backend_copies_directory_and_single_files() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let sub = src.path().join("my_folder");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("inside.txt"), b"hello robo").unwrap();
        let single = src.path().join("solo file.txt");
        fs::write(&single, b"solo data").unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let cfg = TransferConfig {
            backend: TransferBackend::Robocopy,
            threads: 4,
            ..TransferConfig::default()
        };
        let res = dispatch_local_transfer(
            FastTransferMode::Copy,
            &[sub, single],
            dst.path(),
            &cfg,
            |_| ConflictResolution::Overwrite,
            &cancel,
            |_| {},
        );
        assert_eq!(res.backend_used, "robocopy");
        assert_eq!(res.summary.ok, 2);
        assert_eq!(res.summary.failed, 0);
        assert_eq!(
            fs::read(dst.path().join("my_folder/inside.txt")).unwrap(),
            b"hello robo"
        );
        assert_eq!(
            fs::read(dst.path().join("solo file.txt")).unwrap(),
            b"solo data"
        );
    }
}
