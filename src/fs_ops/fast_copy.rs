//! High-speed native file/directory copy & move engine:
//! - Win32 `CopyFileExW` with `COPY_FILE_NO_BUFFERING` for huge files, real-time byte progress,
//!   and immediate mid-file cancellation via `pbCancel` + `LPPROGRESS_ROUTINE`.
//! - 2-lane parallel worker pool (`std::thread::scope`): small/medium files saturate NVMe IOPS
//!   across `threads` workers, while huge files run sequentially (or max 2 streams) to avoid
//!   disk thrashing.
//! - Atomic staging (`NamedTempFile` + persist) is preserved whenever overwriting an existing file;
//!   new files skip per-file `sync_all()` by default for 5x-20x speedup on large directory trees.

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::NamedTempFile;

use crate::config::config_toml::TransferConfig;
use crate::fs_ops::preflight;
use crate::fs_ops::transfer::{preflight_error_code, ConflictResolution, Failure, OpSummary};
use crate::shared::identity::{is_strictly_within, same_entity};

/// Live progress snapshot emitted by both native and external transfer engines.
#[derive(Debug, Clone)]
pub struct FastTransferProgress {
    pub backend: &'static str,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_file: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastTransferMode {
    Copy,
    Move,
}

/// Copies a single file using Win32 `CopyFileExW` on Windows (with optional unbuffered I/O,
/// real-time byte progress delta callback, and mid-file cancellation), or chunked streaming
/// on non-Windows targets.
///
/// When `overwrite` is `true`, copies into a sibling temp file first and atomically swaps it
/// onto `target`, keeping the old target intact if copying fails or is cancelled.
pub fn fast_copy_file(
    source: &Path,
    target: &Path,
    overwrite: bool,
    unbuffered_threshold_bytes: u64,
    fsync_on_new_file: bool,
    cancel_flag: &AtomicBool,
    on_bytes_delta: &(dyn Fn(u64) + Sync),
) -> io::Result<()> {
    if cancel_flag.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "canceled by user",
        ));
    }

    let meta = fs::symlink_metadata(source)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::other(
            "copying links is not supported; source preserved",
        ));
    }
    let file_size = meta.len();
    let use_no_buffering =
        unbuffered_threshold_bytes > 0 && file_size >= unbuffered_threshold_bytes;

    if overwrite {
        let parent = target
            .parent()
            .ok_or_else(|| io::Error::other("destination has no parent"))?;
        let temp = NamedTempFile::new_in(parent)?;
        copy_file_direct(
            source,
            temp.path(),
            true,
            use_no_buffering,
            cancel_flag,
            on_bytes_delta,
        )?;
        temp.as_file().sync_all()?;
        temp.persist(target).map_err(|e| e.error)?;
        Ok(())
    } else {
        copy_file_direct(
            source,
            target,
            false,
            use_no_buffering,
            cancel_flag,
            on_bytes_delta,
        )?;
        if fsync_on_new_file {
            if let Ok(f) = fs::OpenOptions::new().write(true).open(target) {
                let _ = f.sync_all();
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn copy_file_direct(
    source: &Path,
    target: &Path,
    allow_overwrite: bool,
    use_no_buffering: bool,
    cancel_flag: &AtomicBool,
    on_bytes_delta: &(dyn Fn(u64) + Sync),
) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, ERROR_REQUEST_ABORTED, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        CopyFileExW, COPY_FILE_FAIL_IF_EXISTS, COPY_FILE_NO_BUFFERING, PROGRESS_CANCEL,
        PROGRESS_CONTINUE,
    };

    struct CallbackCtx<'a> {
        cancel_flag: &'a AtomicBool,
        on_bytes_delta: &'a (dyn Fn(u64) + Sync),
        last_transferred: u64,
    }

    unsafe extern "system" fn progress_routine(
        _total_file_size: i64,
        total_bytes_transferred: i64,
        _stream_size: i64,
        _stream_bytes_transferred: i64,
        _stream_number: u32,
        _callback_reason: u32,
        _source_file: HANDLE,
        _destination_file: HANDLE,
        data: *const c_void,
    ) -> u32 {
        if data.is_null() {
            return PROGRESS_CONTINUE;
        }
        // SAFETY: `data` points to `CallbackCtx` alive on the stack for the duration of `CopyFileExW`.
        let ctx = unsafe { &mut *(data as *mut CallbackCtx<'_>) };
        let current = total_bytes_transferred.max(0) as u64;
        if current > ctx.last_transferred {
            let delta = current - ctx.last_transferred;
            ctx.last_transferred = current;
            (ctx.on_bytes_delta)(delta);
        }
        if ctx.cancel_flag.load(Ordering::Relaxed) {
            PROGRESS_CANCEL
        } else {
            PROGRESS_CONTINUE
        }
    }

    let src_w: Vec<u16> = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let attempt = |no_buf: bool| -> io::Result<()> {
        let mut flags = 0u32;
        if !allow_overwrite {
            flags |= COPY_FILE_FAIL_IF_EXISTS;
        }
        if no_buf {
            flags |= COPY_FILE_NO_BUFFERING;
        }
        let mut cancel_int: i32 = i32::from(cancel_flag.load(Ordering::Relaxed));
        let mut ctx = CallbackCtx {
            cancel_flag,
            on_bytes_delta,
            last_transferred: 0,
        };
        // SAFETY: UTF-16 buffers, cancel flag, and `ctx` outlive the synchronous `CopyFileExW` call.
        let ok = unsafe {
            CopyFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                Some(progress_routine),
                (&mut ctx as *mut CallbackCtx<'_>) as *const c_void,
                &mut cancel_int,
                flags,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_REQUEST_ABORTED as i32)
            || cancel_flag.load(Ordering::Relaxed)
        {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "canceled by user",
            ));
        }
        Err(err)
    };

    match attempt(use_no_buffering) {
        Ok(()) => Ok(()),
        Err(err)
            if use_no_buffering
                && err.kind() != io::ErrorKind::Interrupted
                && err.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) =>
        {
            // Some virtual/network filesystems reject COPY_FILE_NO_BUFFERING; fall back cleanly.
            attempt(false)
        }
        Err(err) => Err(err),
    }
}

#[cfg(not(windows))]
fn copy_file_direct(
    source: &Path,
    target: &Path,
    allow_overwrite: bool,
    _use_no_buffering: bool,
    cancel_flag: &AtomicBool,
    on_bytes_delta: &(dyn Fn(u64) + Sync),
) -> io::Result<()> {
    use std::io::{Read, Write};
    let mut reader = fs::File::open(source)?;
    let mut opts = fs::OpenOptions::new();
    opts.write(true);
    if allow_overwrite {
        opts.create(true).truncate(true);
    } else {
        opts.create_new(true);
    }
    let mut writer = opts.open(target)?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            drop(writer);
            let _ = fs::remove_file(target);
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "canceled by user",
            ));
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        on_bytes_delta(n as u64);
    }
    Ok(())
}

struct FileJob {
    top_idx: usize,
    source: PathBuf,
    target: PathBuf,
    size: u64,
    overwrite: bool,
    remove_source_after: bool,
}

struct DirCleanup {
    top_idx: usize,
    /// Directories to remove bottom-up after all files under `top_idx` succeed.
    dirs_postorder: Vec<PathBuf>,
}

fn entry_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn overwrite_refusal(
    target: &Path,
    item: &Path,
    same_entity_result: Option<bool>,
) -> Option<(&'static str, &'static str)> {
    match same_entity_result {
        Some(true) => return Some(("same_path", "source and destination are the same item")),
        Some(false) => {}
        None => {
            return Some((
                "io_error",
                "cannot verify that destination is a different item; not overwritten",
            ));
        }
    }
    if target.is_dir() && is_strictly_within(target, item) != Some(false) {
        return Some((
            "overwrite_ancestor",
            "cannot overwrite a folder that contains the source",
        ));
    }
    None
}

/// Runs a high-speed native parallel copy/move batch while preserving `tuif`'s preflight,
/// symlink, ancestor-overwrite, conflict resolution, and cooperative cancellation guarantees.
pub fn run_native_fast_batch<R, P>(
    mode: FastTransferMode,
    items: &[PathBuf],
    destination: &Path,
    config: &TransferConfig,
    mut resolver: R,
    cancel_flag: &Arc<AtomicBool>,
    on_progress: P,
) -> OpSummary
where
    R: FnMut(&Path) -> ConflictResolution,
    P: Fn(FastTransferProgress) + Sync,
{
    let total = items.len() as u32;
    let mut summary = OpSummary {
        total,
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

    let unbuffered_bytes = config.unbuffered_threshold_mb.saturating_mul(1024 * 1024);
    let mut normal_jobs: Vec<FileJob> = Vec::new();
    let mut huge_jobs: Vec<FileJob> = Vec::new();
    let mut dir_cleanups: Vec<DirCleanup> = Vec::new();
    let mut top_item_has_error: Vec<bool> = vec![false; items.len()];
    let mut top_item_resolved: Vec<bool> = vec![false; items.len()];
    let mut total_bytes: u64 = 0;

    // Phase A: Resolve conflicts, perform instant same-volume renames for Move,
    // pre-create directories, and collect file copy tasks.
    for (top_idx, item) in items.iter().enumerate() {
        if cancel_flag.load(Ordering::Relaxed) {
            top_item_resolved[top_idx] = true;
            top_item_has_error[top_idx] = true;
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "canceled".to_string(),
                message: "canceled by user".to_string(),
            });
            continue;
        }

        let Some(file_name) = item.file_name() else {
            top_item_resolved[top_idx] = true;
            top_item_has_error[top_idx] = true;
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "invalid_path".to_string(),
                message: "invalid source path".to_string(),
            });
            continue;
        };
        let target = destination.join(file_name);
        let target_exists = entry_exists(&target);

        let same_res = if target_exists {
            same_entity(item, &target)
        } else {
            Some(false)
        };
        if same_res == Some(true) {
            top_item_resolved[top_idx] = true;
            summary.skipped += 1;
            continue;
        }

        let resolution = resolver(item);
        if target_exists && matches!(resolution, ConflictResolution::Skip) {
            top_item_resolved[top_idx] = true;
            summary.skipped += 1;
            continue;
        }

        let Ok(meta) = fs::symlink_metadata(item) else {
            top_item_resolved[top_idx] = true;
            top_item_has_error[top_idx] = true;
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "not_found".to_string(),
                message: "source not found".to_string(),
            });
            continue;
        };

        if meta.file_type().is_symlink() {
            top_item_resolved[top_idx] = true;
            top_item_has_error[top_idx] = true;
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "io_error".to_string(),
                message: "copying links is not supported; source preserved".to_string(),
            });
            continue;
        }

        if target_exists {
            match resolution {
                ConflictResolution::Reject => {
                    let (code, msg) = overwrite_refusal(&target, item, same_res)
                        .unwrap_or(("conflict", "destination already exists"));
                    top_item_resolved[top_idx] = true;
                    top_item_has_error[top_idx] = true;
                    summary.failed += 1;
                    summary.failures.push(Failure {
                        path: item.clone(),
                        code: code.to_string(),
                        message: msg.to_string(),
                    });
                    continue;
                }
                ConflictResolution::Skip => unreachable!(),
                ConflictResolution::Overwrite => {
                    if let Some((code, msg)) = overwrite_refusal(&target, item, same_res) {
                        top_item_resolved[top_idx] = true;
                        top_item_has_error[top_idx] = true;
                        summary.failed += 1;
                        summary.failures.push(Failure {
                            path: item.clone(),
                            code: code.to_string(),
                            message: msg.to_string(),
                        });
                        continue;
                    }
                    if meta.is_dir() != target.is_dir() {
                        top_item_resolved[top_idx] = true;
                        top_item_has_error[top_idx] = true;
                        summary.failed += 1;
                        summary.failures.push(Failure {
                            path: item.clone(),
                            code: "conflict".to_string(),
                            message: format!(
                                "cannot overwrite: `{}` and `{}` are not both files or both folders",
                                item.display(),
                                target.display()
                            ),
                        });
                        continue;
                    }
                }
            }
        }

        // Fast path: same-volume Move (when not merging onto an existing directory).
        if mode == FastTransferMode::Move
            && !(target_exists && meta.is_dir())
            && fs::rename(item, &target).is_ok()
        {
            top_item_resolved[top_idx] = true;
            summary.ok += 1;
            continue;
        }

        if meta.is_dir() {
            let mut postorder = Vec::new();
            let walk_res = collect_dir_jobs(
                top_idx,
                item,
                &target,
                mode == FastTransferMode::Move,
                unbuffered_bytes,
                cancel_flag,
                &mut normal_jobs,
                &mut huge_jobs,
                &mut postorder,
                &mut total_bytes,
            );
            if let Err((code, msg)) = walk_res {
                top_item_resolved[top_idx] = true;
                top_item_has_error[top_idx] = true;
                summary.failed += 1;
                summary.failures.push(Failure {
                    path: item.clone(),
                    code: code.to_string(),
                    message: msg,
                });
            } else if mode == FastTransferMode::Move {
                dir_cleanups.push(DirCleanup {
                    top_idx,
                    dirs_postorder: postorder,
                });
            }
        } else {
            let size = meta.len();
            total_bytes = total_bytes.saturating_add(size);
            let job = FileJob {
                top_idx,
                source: item.clone(),
                target,
                size,
                overwrite: target_exists,
                remove_source_after: mode == FastTransferMode::Move,
            };
            if unbuffered_bytes > 0 && size >= unbuffered_bytes {
                huge_jobs.push(job);
            } else {
                normal_jobs.push(job);
            }
        }
    }

    // Phase B: Execute file copy jobs across 2 lanes (parallel normal + bounded huge).
    let files_total = normal_jobs.len() + huge_jobs.len();
    let files_done = AtomicUsize::new(0);
    let bytes_done = AtomicU64::new(0);
    let last_emit = Mutex::new(Instant::now() - Duration::from_secs(1));
    let current_file_name = Mutex::new(String::new());
    let errors_by_top: Mutex<Vec<(usize, &'static str, String)>> = Mutex::new(Vec::new());

    let emit_progress = |force: bool| {
        let should_emit = if force {
            true
        } else if let Ok(mut last) = last_emit.lock() {
            if last.elapsed() >= Duration::from_millis(80) {
                *last = Instant::now();
                true
            } else {
                false
            }
        } else {
            false
        };
        if should_emit {
            let current = current_file_name
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            on_progress(FastTransferProgress {
                backend: "native",
                files_done: files_done.load(Ordering::Relaxed),
                files_total,
                bytes_done: bytes_done.load(Ordering::Relaxed),
                bytes_total: total_bytes,
                current_file: current,
            });
        }
    };

    if files_total > 0 {
        emit_progress(true);
    }

    let run_job = |job: FileJob| {
        if cancel_flag.load(Ordering::Relaxed) {
            if let Ok(mut errs) = errors_by_top.lock() {
                errs.push((job.top_idx, "canceled", "canceled by user".to_string()));
            }
            return;
        }
        let fname = job
            .source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Ok(mut cur) = current_file_name.lock() {
            *cur = fname;
        }
        emit_progress(false);

        let on_delta = |delta: u64| {
            bytes_done.fetch_add(delta, Ordering::Relaxed);
            emit_progress(false);
        };

        let copy_res = fast_copy_file(
            &job.source,
            &job.target,
            job.overwrite,
            unbuffered_bytes,
            config.fsync_on_new_file,
            cancel_flag,
            &on_delta,
        );

        match copy_res {
            Ok(()) => {
                if job.remove_source_after {
                    if let Err(e) = fs::remove_file(&job.source) {
                        if let Ok(mut errs) = errors_by_top.lock() {
                            errs.push((job.top_idx, "io_error", e.to_string()));
                        }
                        return;
                    }
                }
                if job.size == 0 {
                    emit_progress(false);
                }
                files_done.fetch_add(1, Ordering::Relaxed);
                emit_progress(false);
            }
            Err(e) => {
                let code = if e.kind() == io::ErrorKind::Interrupted {
                    "canceled"
                } else {
                    "io_error"
                };
                if let Ok(mut errs) = errors_by_top.lock() {
                    errs.push((job.top_idx, code, e.to_string()));
                }
            }
        }
    };

    // Lane 1: parallel normal files
    if !normal_jobs.is_empty() {
        let worker_count = config.threads.clamp(1, 32).min(normal_jobs.len());
        let queue = Mutex::new(VecDeque::from(normal_jobs));
        std::thread::scope(|s| {
            for _ in 0..worker_count {
                s.spawn(|| loop {
                    if cancel_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some(job) = next else {
                        break;
                    };
                    run_job(job);
                });
            }
        });
    }

    // Lane 2: huge files (bounded to 1 stream for sequential NVMe/HDD throughput)
    for job in huge_jobs {
        if cancel_flag.load(Ordering::Relaxed) {
            if let Ok(mut errs) = errors_by_top.lock() {
                errs.push((job.top_idx, "canceled", "canceled by user".to_string()));
            }
            continue;
        }
        run_job(job);
    }

    // Aggregate per-top-item errors
    let mut first_error_per_top: Vec<Option<(&'static str, String)>> = vec![None; items.len()];
    if let Ok(errs) = errors_by_top.into_inner() {
        for (top_idx, code, msg) in errs {
            top_item_has_error[top_idx] = true;
            if first_error_per_top[top_idx].is_none() {
                first_error_per_top[top_idx] = Some((code, msg));
            }
        }
    }

    // Phase C: For cross-volume directory Move, remove emptied source directories bottom-up
    // ONLY when the entire subtree transferred without error (R-31-7).
    for cleanup in dir_cleanups {
        if top_item_has_error[cleanup.top_idx] || cancel_flag.load(Ordering::Relaxed) {
            continue;
        }
        for dir in cleanup.dirs_postorder {
            if let Err(e) = fs::remove_dir(&dir) {
                top_item_has_error[cleanup.top_idx] = true;
                if first_error_per_top[cleanup.top_idx].is_none() {
                    first_error_per_top[cleanup.top_idx] = Some(("io_error", e.to_string()));
                }
                break;
            }
        }
    }

    // Finalize top-level summary
    for (top_idx, item) in items.iter().enumerate() {
        if top_item_resolved[top_idx] {
            continue;
        }
        if let Some((code, msg)) = first_error_per_top[top_idx].take() {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: code.to_string(),
                message: msg,
            });
        } else if cancel_flag.load(Ordering::Relaxed) && top_item_has_error[top_idx] {
            summary.failed += 1;
            summary.failures.push(Failure {
                path: item.clone(),
                code: "canceled".to_string(),
                message: "canceled by user".to_string(),
            });
        } else {
            summary.ok += 1;
        }
    }

    if files_total > 0 {
        emit_progress(true);
    }

    summary
}

#[allow(clippy::too_many_arguments)]
fn collect_dir_jobs(
    top_idx: usize,
    source_dir: &Path,
    target_dir: &Path,
    is_move: bool,
    unbuffered_bytes: u64,
    cancel_flag: &AtomicBool,
    normal_jobs: &mut Vec<FileJob>,
    huge_jobs: &mut Vec<FileJob>,
    dirs_postorder: &mut Vec<PathBuf>,
    total_bytes: &mut u64,
) -> Result<(), (&'static str, String)> {
    if cancel_flag.load(Ordering::Relaxed) {
        return Err(("canceled", "canceled by user".to_string()));
    }

    if entry_exists(target_dir) {
        if !target_dir.is_dir() {
            return Err((
                "conflict",
                format!(
                    "cannot merge folder `{}` onto non-folder `{}`",
                    source_dir.display(),
                    target_dir.display()
                ),
            ));
        }
        if is_strictly_within(source_dir, target_dir) != Some(false)
            || is_strictly_within(target_dir, source_dir) != Some(false)
        {
            return Err((
                "overwrite_ancestor",
                format!(
                    "`{}` and `{}` are nested; not merged",
                    source_dir.display(),
                    target_dir.display()
                ),
            ));
        }
    } else {
        fs::create_dir(target_dir).map_err(|e| ("io_error", e.to_string()))?;
    }

    let entries = fs::read_dir(source_dir).map_err(|e| ("io_error", e.to_string()))?;
    for entry in entries {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(("canceled", "canceled by user".to_string()));
        }
        let entry = entry.map_err(|e| ("io_error", e.to_string()))?;
        let child_src = entry.path();
        let child_dst = target_dir.join(entry.file_name());
        let meta = fs::symlink_metadata(&child_src).map_err(|e| ("io_error", e.to_string()))?;
        if meta.file_type().is_symlink() {
            return Err((
                "io_error",
                "copying links is not supported; source preserved".to_string(),
            ));
        }
        if meta.is_dir() {
            collect_dir_jobs(
                top_idx,
                &child_src,
                &child_dst,
                is_move,
                unbuffered_bytes,
                cancel_flag,
                normal_jobs,
                huge_jobs,
                dirs_postorder,
                total_bytes,
            )?;
        } else {
            let dst_exists = entry_exists(&child_dst);
            if dst_exists && child_dst.is_dir() {
                return Err((
                    "conflict",
                    format!(
                        "cannot overwrite folder `{}` with file `{}`",
                        child_dst.display(),
                        child_src.display()
                    ),
                ));
            }
            let size = meta.len();
            *total_bytes = total_bytes.saturating_add(size);
            let job = FileJob {
                top_idx,
                source: child_src,
                target: child_dst,
                size,
                overwrite: dst_exists,
                remove_source_after: is_move,
            };
            if unbuffered_bytes > 0 && size >= unbuffered_bytes {
                huge_jobs.push(job);
            } else {
                normal_jobs.push(job);
            }
        }
    }

    if is_move {
        dirs_postorder.push(source_dir.to_path_buf());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_native_copies_many_nested_files_in_parallel_and_reports_progress() {
        let src_tmp = tempfile::tempdir().unwrap();
        let dst_tmp = tempfile::tempdir().unwrap();
        let root_folder = src_tmp.path().join("bulk");
        for sub in 0..5 {
            let sub_dir = root_folder.join(format!("sub_{sub}"));
            fs::create_dir_all(&sub_dir).unwrap();
            for i in 0..20 {
                fs::write(
                    sub_dir.join(format!("file_{i:02}.bin")),
                    format!("payload-{sub}-{i}").repeat(100),
                )
                .unwrap();
            }
        }

        let cancel = Arc::new(AtomicBool::new(false));
        let last_progress: Mutex<Option<FastTransferProgress>> = Mutex::new(None);
        let cfg = TransferConfig {
            threads: 4,
            ..TransferConfig::default()
        };

        let summary = run_native_fast_batch(
            FastTransferMode::Copy,
            std::slice::from_ref(&root_folder),
            dst_tmp.path(),
            &cfg,
            |_| ConflictResolution::Overwrite,
            &cancel,
            |p| {
                *last_progress.lock().unwrap() = Some(p);
            },
        );

        assert_eq!(summary.ok, 1);
        assert_eq!(summary.failed, 0);
        let progress = last_progress.into_inner().unwrap().unwrap();
        assert_eq!(progress.files_total, 100);
        assert_eq!(progress.files_done, 100);
        assert_eq!(progress.bytes_done, progress.bytes_total);
        assert!(dst_tmp.path().join("bulk/sub_4/file_19.bin").is_file());
    }

    #[test]
    fn fast_native_overwrite_replaces_atomically_and_skip_preserves_target() {
        let src_tmp = tempfile::tempdir().unwrap();
        let dst_tmp = tempfile::tempdir().unwrap();
        let a = src_tmp.path().join("a.txt");
        let b = src_tmp.path().join("b.txt");
        fs::write(&a, b"new-a").unwrap();
        fs::write(&b, b"new-b").unwrap();
        fs::write(dst_tmp.path().join("a.txt"), b"old-a").unwrap();
        fs::write(dst_tmp.path().join("b.txt"), b"old-b").unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let cfg = TransferConfig::default();
        let summary = run_native_fast_batch(
            FastTransferMode::Copy,
            &[a, b],
            dst_tmp.path(),
            &cfg,
            |p| {
                if p.file_name().unwrap() == "a.txt" {
                    ConflictResolution::Overwrite
                } else {
                    ConflictResolution::Skip
                }
            },
            &cancel,
            |_| {},
        );

        assert_eq!(summary.ok, 1);
        assert_eq!(summary.skipped, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(fs::read(dst_tmp.path().join("a.txt")).unwrap(), b"new-a");
        assert_eq!(fs::read(dst_tmp.path().join("b.txt")).unwrap(), b"old-b");
    }

    #[test]
    fn fast_native_honors_cancel_flag() {
        let src_tmp = tempfile::tempdir().unwrap();
        let dst_tmp = tempfile::tempdir().unwrap();
        let f = src_tmp.path().join("item.bin");
        fs::write(&f, vec![42u8; 64 * 1024]).unwrap();

        let cancel = Arc::new(AtomicBool::new(true));
        let cfg = TransferConfig::default();
        let summary = run_native_fast_batch(
            FastTransferMode::Copy,
            std::slice::from_ref(&f),
            dst_tmp.path(),
            &cfg,
            |_| ConflictResolution::Overwrite,
            &cancel,
            |_| {},
        );

        assert_eq!(summary.ok, 0);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.failures[0].code, "canceled");
        assert!(!dst_tmp.path().join("item.bin").exists());
    }
}
