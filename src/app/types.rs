//! Shared types for the application state: overlays, clipboard, tree nodes, transfers.

use super::*;

/// Number of fixed items in the right-click ActionMenu (before the external app entries).
/// Order: Open in tuif, Open with Windows Default App, Run Script, Copy, Cut, Paste, Rename, Delete, New File, New Folder, Create ZIP, Extract ZIP, Properties.
pub const ACTION_MENU_FIXED_COUNT: usize = 13;

/// Background completion payload for `chafa` image rendering in the built-in overlay.
pub struct ImageRenderDone {
    pub generation: u64,
    pub cols: u16,
    pub rows: u16,
    pub format: crate::viewer::image::ImageRenderFormat,
    pub result: Result<(crate::viewer::image::RenderedImage, u64), String>,
}

/// Data for an active conflict confirmation prompt.
pub struct ConflictPromptData {
    pub file_name: String,
    pub reply_tx: mpsc::Sender<ConflictChoice>,
    pub cursor: usize,
}

/// Messages sent from the background transfer thread to the main event loop.
pub enum TransferMessage {
    Progress(crate::fs_ops::fast_copy::FastTransferProgress),
    ConflictPrompt {
        file_name: String,
        reply_tx: mpsc::Sender<ConflictChoice>,
    },
    Finished {
        skipped: usize,
        succeeded: usize,
        failed: usize,
        cancelled: bool,
        error_msg: Option<String>,
        is_cut: bool,
    },
}

#[derive(Clone, Copy)]
enum TransferKind {
    Copy,
    Move,
    RemoteMove,
}

/// A cancellable transfer needs only a start time and terminal messages.
pub struct ActiveTransfer {
    pub cancel_flag: Arc<AtomicBool>,
    pub rx: mpsc::Receiver<TransferMessage>,
    pub started_at: Instant,
    pub conflict_prompt: Option<ConflictPromptData>,
    pub progress: Option<crate::fs_ops::fast_copy::FastTransferProgress>,
    kind: TransferKind,
    pub(super) clipboard_sequence: Option<u32>,
}

impl ActiveTransfer {
    pub fn new(
        mode: ClipMode,
        cancel_flag: Arc<AtomicBool>,
        rx: mpsc::Receiver<TransferMessage>,
    ) -> Self {
        Self {
            cancel_flag,
            rx,
            started_at: Instant::now(),
            conflict_prompt: None,
            progress: None,
            clipboard_sequence: None,
            kind: match mode {
                ClipMode::Copy => TransferKind::Copy,
                ClipMode::Cut => TransferKind::Move,
            },
        }
    }

    pub(super) fn remote_move(
        cancel_flag: Arc<AtomicBool>,
        rx: mpsc::Receiver<TransferMessage>,
    ) -> Self {
        Self {
            kind: TransferKind::RemoteMove,
            ..Self::new(ClipMode::Cut, cancel_flag, rx)
        }
    }

    pub(super) fn is_remote_move(&self) -> bool {
        matches!(self.kind, TransferKind::RemoteMove)
    }

    pub(super) fn status_at(&self, now: Instant) -> Option<String> {
        if self.cancel_flag.load(Ordering::Relaxed) {
            return Some(
                background::busy_status(self.started_at, now, "Cancelling...")
                    .unwrap_or_else(|| "Cancelling...".to_string()),
            );
        }
        if self.conflict_prompt.is_some() {
            return Some("Waiting for confirmation...".to_string());
        }
        let label = match self.kind {
            TransferKind::Copy => "Copying",
            TransferKind::Move | TransferKind::RemoteMove => "Moving",
        };
        if let Some(p) = &self.progress {
            let elapsed_secs = now.saturating_duration_since(self.started_at).as_secs_f64();
            let detail = if p.bytes_total > 0 {
                let speed = if elapsed_secs >= 0.1 {
                    let bps = (p.bytes_done as f64 / elapsed_secs) as u64;
                    format!(", {}/s", format_transfer_bytes(bps))
                } else {
                    String::new()
                };
                format!(
                    "{label} [{}] {}/{} ({} / {}{speed})",
                    p.backend,
                    p.files_done,
                    p.files_total,
                    format_transfer_bytes(p.bytes_done),
                    format_transfer_bytes(p.bytes_total),
                )
            } else {
                format!(
                    "{label} [{}] {}/{} files",
                    p.backend, p.files_done, p.files_total
                )
            };
            let suffix = if p.current_file.is_empty() {
                " (Esc:Cancel)".to_string()
            } else {
                format!(" - {} (Esc:Cancel)", p.current_file)
            };
            return Some(format!("{detail}{suffix}"));
        }
        let fallback_label = match self.kind {
            TransferKind::Copy => "Copying...",
            TransferKind::Move | TransferKind::RemoteMove => "Moving...",
        };
        background::busy_status(self.started_at, now, fallback_label)
    }
}

fn format_transfer_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickTarget {
    FileItem(usize),
    TreeItem(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    FileList,
    Tree,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteNodeInfo {
    ProfileRoot(String), // profile_id
    Directory { profile_id: String, path: String },
}

#[derive(Debug, Clone)]
pub struct TreeNode {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub expanded: bool,
    pub remote: Option<RemoteNodeInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipMode {
    Copy,
    Cut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetDestination {
    Local(PathBuf),
    Remote { profile_id: String, path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardItem {
    Local(PathBuf),
    Remote { profile_id: String, path: String },
}

impl ClipboardItem {
    pub fn name(&self) -> String {
        match self {
            ClipboardItem::Local(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            ClipboardItem::Remote { path, .. } => rpath::file_name(path),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileClipboard {
    pub mode: ClipMode,
    pub items: Vec<ClipboardItem>,
}

impl FileClipboard {
    pub(super) fn for_paste(
        internal: Option<&Self>,
        owned_sequence: Option<u32>,
        current_sequence: u32,
        os: Option<crate::fs_ops::os_clipboard::OsClipboardPayload>,
    ) -> Option<Self> {
        if owned_sequence == Some(current_sequence) {
            return internal.cloned();
        }
        if let Some(os) = os {
            return Some(Self {
                mode: match os.effect {
                    crate::fs_ops::os_clipboard::ClipboardEffect::Copy => ClipMode::Copy,
                    crate::fs_ops::os_clipboard::ClipboardEffect::Move => ClipMode::Cut,
                },
                items: os.paths.into_iter().map(ClipboardItem::Local).collect(),
            });
        }
        if owned_sequence.is_none() {
            internal.cloned()
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputPromptKind {
    PathBar,
    Search,
    Rename { target: PathBuf },
    RenameRemote { target: String },
    NewFile,
    NewFolder,
    ZipCreate,
    ZipExtract { zip_path: PathBuf },
}

/// A pending delete is a choice, never an editable text prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteRequest {
    Local {
        permanent: bool,
        targets: Vec<PathBuf>,
    },
    Remote {
        targets: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayMode {
    None,
    ConfirmDelete {
        request: DeleteRequest,
        confirm_selected: bool,
    },
    Input {
        kind: InputPromptKind,
        title: String,
        buffer: String,
    },
    PasswordPrompt {
        profile_id: String,
        title: String,
        buffer: String,
        save_password: bool,
    },
    HostKeyConfirm {
        endpoint: String,
        fingerprint: String,
    },
    ConnectionManager {
        cursor: usize,
    },
    ConnectionEdit {
        is_new: bool,
        profile: ConnectionProfile,
        cursor: usize,
        password_buffer: String,
    },
    SortMenu {
        cursor: usize,
    },
    ListPopup {
        title: String,
        items: Vec<String>,
        cursor: usize,
        is_jump_list: bool,
    },
    ActionMenu {
        cursor: usize,
    },
    RunScriptMenu {
        path: PathBuf,
        cursor: usize,
    },
    MenuBar {
        cat_idx: usize,
        item_idx: usize,
    },
    Viewer {
        path: PathBuf,
        title: String,
        is_markdown: bool,
        preview_mode: bool,
        raw_lines: Vec<String>,
        preview_lines: Option<Vec<String>>,
        scroll_y: usize,
        scroll_x: usize,
        search_query: Option<String>,
        search_input: Option<String>,
        matching_lines: Vec<usize>,
        match_cursor: Option<usize>,
    },
    ImageViewer {
        path: PathBuf,
        title: String,
        format: crate::viewer::image::ImageRenderFormat,
        file_size: u64,
        rendered: Option<crate::viewer::image::RenderedImage>,
        error: Option<String>,
        render_cols: u16,
        render_rows: u16,
        generation: u64,
    },
}

/// Request returned to the main loop when an external CUI tool needs terminal handoff.
#[derive(Debug, Clone)]
pub struct PendingExternalLaunch {
    pub app_name: String,
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub pause_on_exit: bool,
}

pub struct AppState {
    pub current_dir: PathBuf,
    pub entries: Vec<Entry>,
    pub visible_indices: Vec<usize>,
    pub focused_vis_idx: usize,
    pub list_rows_per_col: usize,
    pub term_width: u16,
    pub term_height: u16,
    pub last_click: Option<(Instant, ClickTarget)>,
    /// Mouse column and tree width at the beginning of a splitter drag.
    pub(super) tree_resize_origin: Option<(u16, u16)>,
    pub selected_paths: HashSet<PathBuf>,
    pub drives: Vec<String>,
    pub expanded_dirs: HashSet<String>,
    pub tree_children_cache: HashMap<String, Vec<(String, PathBuf)>>,
    pub tree_nodes: Vec<TreeNode>,
    pub tree_cursor: usize,
    pub focus_pane: FocusPane,
    pub ui_state: UiStateData,
    pub nav_data: NavigationData,
    pub keymap: Keymap,
    pub external_apps: Vec<ExternalAppEntry>,
    pub clipboard: Option<FileClipboard>,
    pub(super) clipboard_sequence: Option<u32>,
    pub(super) clipboard_exported: bool,
    pub search_query: String,
    pub search_regex: bool,
    pub overlay: OverlayMode,
    pub status_message: String,
    pub should_quit: bool,
    pub should_cd_on_exit: bool,
    pub pending_launch: Option<PendingExternalLaunch>,
    pub pending_fuzzy: Option<PendingFuzzySearch>,
    pub remote_profiles: Vec<ConnectionProfile>,
    pub known_hosts: KnownHosts,
    pub remote_session: Option<Arc<RemoteSession>>,
    pub remote_dir: Option<String>,
    pub pending_handshake: Option<PendingHandshake>,
    pub active_transfer: Option<ActiveTransfer>,
    pub(super) background_operation: Option<background::BackgroundOperation>,
    pub theme: crate::theme::Theme,
    pub general: crate::config::config_toml::GeneralConfig,
    pub layout: crate::config::config_toml::LayoutConfig,
    pub transfer: crate::config::config_toml::TransferConfig,
    pub pane: crate::config::config_toml::PaneConfig,
    pub viewer: crate::config::config_toml::ViewerConfig,
    pub properties: crate::config::config_toml::PropertiesConfig,
    pub pane_host: Option<crate::pane_ipc::host::PaneHost>,
    pub live_preview_enabled: bool,
    pub(super) last_live_preview_path: Option<PathBuf>,
    pub(super) live_preview_dirty_at: Option<Instant>,
    pub(super) image_render_rx: Option<mpsc::Receiver<ImageRenderDone>>,
    pub(super) image_render_cancel: Option<Arc<AtomicBool>>,
    pub(super) image_render_gen: u64,
    pub(super) sixel_needs_clear: bool,
    pub sixel_painted: Option<(ratatui::layout::Rect, u64)>,
}

pub fn normalize_tree_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', "\\");
    let trimmed = s.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.as_bytes().get(1) == Some(&b':') {
        format!("{}\\", trimmed.to_ascii_uppercase())
    } else {
        trimmed.to_ascii_uppercase()
    }
}

pub fn tree_node_key(node: &TreeNode) -> String {
    match &node.remote {
        None => normalize_tree_key(&node.path),
        Some(RemoteNodeInfo::ProfileRoot(id)) => format!("remote-root:{id}"),
        Some(RemoteNodeInfo::Directory { profile_id, path }) => {
            format!("remote:{profile_id}:{path}")
        }
    }
}
