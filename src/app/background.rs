//! A single blocking file operation runs off the UI thread. Only the UI thread
//! changes AppState; workers return a final status message through a channel.

use super::*;

const SHOW_DELAY: Duration = Duration::from_millis(200);
const FRAME_INTERVAL_MS: u128 = 150;

/// Shared delayed animation for file operations and cancellable transfers.
pub(super) fn busy_status(started: Instant, now: Instant, label: &str) -> Option<String> {
    let elapsed = now.saturating_duration_since(started);
    if elapsed < SHOW_DELAY {
        return None;
    }
    let frame = (elapsed.saturating_sub(SHOW_DELAY).as_millis() / FRAME_INTERVAL_MS) % 4;
    let spinner = ['|', '/', '-', '\\'][frame as usize];
    Some(format!("{spinner} {label}"))
}

#[derive(Clone, Copy, Debug)]
enum OperationKind {
    Delete,
    Trash,
    RemoteDelete,
    ZipCreate,
    ZipExtract,
}

impl OperationKind {
    fn label(self) -> &'static str {
        match self {
            Self::Delete => "Deleting...",
            Self::Trash => "Moving to Trash...",
            Self::RemoteDelete => "Deleting remote items...",
            Self::ZipCreate => "Compressing ZIP...",
            Self::ZipExtract => "Extracting ZIP...",
        }
    }

    fn clears_selection(self) -> bool {
        matches!(self, Self::Delete | Self::Trash | Self::RemoteDelete)
    }
}

pub(super) struct BackgroundOperation {
    started: Instant,
    kind: OperationKind,
    rx: mpsc::Receiver<String>,
}

impl BackgroundOperation {
    fn status_at(&self, now: Instant) -> Option<String> {
        busy_status(self.started, now, self.kind.label())
    }
}

impl AppState {
    pub fn is_operation_running(&self) -> bool {
        self.background_operation.is_some()
    }

    pub fn background_status(&self) -> Option<String> {
        let now = Instant::now();
        self.background_operation
            .as_ref()
            .and_then(|operation| operation.status_at(now))
            .or_else(|| {
                self.active_transfer
                    .as_ref()
                    .and_then(|transfer| transfer.status_at(now))
            })
    }

    fn start_background_operation(
        &mut self,
        kind: OperationKind,
        work: impl FnOnce() -> String + Send + 'static,
    ) {
        if self.is_operation_running() || self.active_transfer.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        match std::thread::Builder::new()
            .name("tuif-file-operation".into())
            .spawn(move || {
                let _ = tx.send(work());
            }) {
            Ok(_) => {
                self.cancel_tree_resize();
                self.overlay = OverlayMode::None;
                self.background_operation = Some(BackgroundOperation { started, kind, rx });
            }
            Err(error) => self.status_message = format!("Cannot start operation: {error}"),
        }
    }

    pub fn poll_background_operation(&mut self) {
        let Some(operation) = &self.background_operation else {
            return;
        };
        let message = match operation.rx.try_recv() {
            Ok(message) => message,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                "Operation failed (worker disconnected)".to_string()
            }
        };
        let clear_selection = operation.kind.clears_selection();
        self.background_operation = None;
        if clear_selection {
            self.selected_paths.clear();
        }
        self.reload_dir();
        self.status_message = message;
    }

    pub(super) fn start_local_delete(&mut self, targets: Vec<PathBuf>, permanent: bool) {
        if targets.is_empty() {
            return;
        }
        if targets
            .iter()
            .any(|p| !crate::shared::abs_path::is_absolute_path_buf(p))
        {
            self.status_message = "Delete failed: source path must be absolute".to_string();
            return;
        }
        let permanent = permanent || !self.general.delete_to_trash;
        let kind = if permanent {
            OperationKind::Delete
        } else {
            OperationKind::Trash
        };
        self.start_background_operation(kind, move || {
            let summary = if permanent {
                delete::delete_permanently(&targets)
            } else {
                delete::delete_to_trash(&targets)
            };
            let mut message = format!(
                "Delete complete: {} succeeded / {} failed",
                summary.ok, summary.failed
            );
            if let Some(failure) = summary.failures.first() {
                message.push_str(&format!(
                    " | {} ({})",
                    failure.message,
                    failure
                        .path
                        .file_name()
                        .unwrap_or(failure.path.as_os_str())
                        .to_string_lossy()
                ));
            }
            message
        });
    }

    pub(super) fn start_remote_delete(&mut self, targets: Vec<String>) {
        if targets.is_empty() {
            return;
        }
        let Some(session) = self.remote_session.clone() else {
            self.status_message = "Remote delete failed: not connected".to_string();
            return;
        };
        self.start_background_operation(OperationKind::RemoteDelete, move || {
            let mut succeeded = 0;
            let mut failed = 0;
            for target in targets {
                match session.remove_recursive(&target) {
                    Ok(()) => succeeded += 1,
                    Err(_) => failed += 1,
                }
            }
            format!("Remote delete complete: {succeeded} succeeded / {failed} failed")
        });
    }

    pub(super) fn start_zip_create(&mut self, output: String) {
        // Capture the same targets/base directory as the foreground path did.
        // Hooks and filesystem planning are constructed only on the worker.
        let targets = self.operation_targets();
        let base_dir = if self.focus_pane == FocusPane::Tree {
            targets
                .first()
                .and_then(|p| p.parent())
                .unwrap_or(&self.current_dir)
        } else {
            &self.current_dir
        }
        .to_string_lossy()
        .into_owned();
        let targets: Vec<_> = targets
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.start_background_operation(OperationKind::ZipCreate, move || {
            let hooks = crate::archive::create::CreateHooks::none();
            match crate::archive::guarded::create_guarded(
                &targets, &output, &base_dir, false, &hooks,
            ) {
                Ok(result) => {
                    let mut message = format!(
                        "Created ZIP ({} entries): {}",
                        result.entries,
                        result.output_path.display()
                    );
                    if result.skipped_links > 0 {
                        message.push_str(&format!(" / {} links skipped", result.skipped_links));
                    }
                    message
                }
                Err(error) => format!("ZIP compression error: {}", error.message),
            }
        });
    }

    pub(super) fn start_zip_extract(&mut self, zip_path: PathBuf, destination: String) {
        let zip_path = zip_path.to_string_lossy().into_owned();
        let base_dir = self.current_dir.to_string_lossy().into_owned();
        self.start_background_operation(OperationKind::ZipExtract, move || {
            let env = crate::archive::extract_plan::ExtractEnv::real();
            let hooks = crate::archive::extract::ExtractHooks::none();
            let resolutions = HashMap::new();
            match crate::archive::guarded::extract_guarded(
                &zip_path,
                &destination,
                &base_dir,
                &env,
                &resolutions,
                &hooks,
            ) {
                Ok(result) => format!(
                    "Extracted ZIP ({} files): {}",
                    result.extracted,
                    result.destination.display()
                ),
                Err(error) => format!("ZIP extraction error: {}", error.message),
            }
        });
    }
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;
