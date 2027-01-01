//! `config/config_toml.rs` (renamed from `keymap.rs`, SPEC-0200-0001 §3.11.3 H-1): reads `config.toml`
//! at startup, ONCE, in ONE TOML parse: the `input_keymap_custom` table (SPEC-0300-0010 R-45;
//! §3.6.11.3, MUST-86 "recommendation A") and the top-level `ui_theme` (SPEC-0300-0017 R-917).
//! This module hands back each keymap entry's RAW value plus a structural parse error (with a 1-based
//! line number when one can be recovered) and the RAW `ui_theme`; it performs NO per-element validation:
//! no known-action-id check (R-45-4 (i)), no key-string grammar check (R-45-4-1), no `delete`+Shift
//! rejection (R-18-2) -- all of that lives in the TypeScript
//! `features/keyboard/keymap-validate.ts::validateKeymapEntries` (§6.1: `config/` may not own
//! key-processing logic; the previous design that put this validation in Rust was withdrawn by
//! architecture-guardian MUST-86 because it re-implemented the grammar a second time and drifted from
//! the actual TS-side matcher, see docs/architecture/proposals/SPEC-0200-0001.md §3.6.11.3). Judging the
//! words of `ui_theme` is `shared::schema::ui_theme::interpret_ui_theme`'s job (R-917-3).
//!
//! `config/config_toml.rs` is also the ONLY reader of `config.toml` (MUST-92 as rewritten by H-1):
//! there is no `save`/write path for `config.toml` anywhere in this crate (`config/io.rs`, the former
//! read/write module, was deleted). AC-63/AC-630/AC-960 ("app operations never change config.toml's
//! bytes or mtime") are therefore checked against THIS module's `load` alone.
//!
//! ```ignore
//! pub fn load(path: &Path) -> ConfigTomlLoadResult
//! ```
//!
//! - Missing file (`NotFound`) => the default result: no entries, no error, `ui_theme: Missing`
//!   (R-45-1 / R-917-5 (1): no notice, no file is created).
//! - The whole file cannot be read (a TOML syntax error, non-UTF-8 bytes, or any other I/O error such as
//!   a permission error) => `keymap.parse_error: Some { whole_file: true }` and `ui_theme: Missing`
//!   (R-917-5 (2); the file is NEVER renamed, backed up, or rewritten -- unlike
//!   `config::navigation`/`config::ui_state`, there is no `.bak` recovery here, because `config.toml` is
//!   a human-edited, read-only-to-the-app file). `line` is `None` when no byte offset is available
//!   (SHOULD-121).
//! - The file parses as TOML but `input_keymap_custom` is not a table => `entries: []`,
//!   `parse_error: Some { whole_file: false }`, and `ui_theme` is read as usual (R-917-5 (3), 確定 #16).
//! - Otherwise every key of the table becomes one `RawKeymapEntry`; `value` is `Some(s)` when the TOML
//!   value is a string, `None` for any other type (AC-62 (iv) / MUST-86 (iv), e.g. `sort_menu = 123`).

use std::fs;
use std::io;
use std::path::Path;

use crate::shared::schema::ui_theme::UiThemeRaw;
use crate::theme::{CustomColors, Theme};

/// One raw `input_keymap_custom` table entry, before any validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawKeymapEntry {
    pub action_id: String,
    /// `None` when the TOML value exists but is not a string (AC-62 (iv)).
    pub value: Option<String>,
}

/// R-45-2: a structural failure. `line` is the 1-based line number derived from the underlying
/// `toml::de::Error`'s byte-offset span, when one is available. `whole_file` tells whether the WHOLE
/// file could not be read (R-917-5 (2): the notice also says the theme fell back to the default) or
/// only `input_keymap_custom` had the wrong type (R-917-5 (3): the theme is unaffected).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapParseError {
    pub message: String,
    pub line: Option<u32>,
    pub whole_file: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeymapRawLoadResult {
    pub entries: Vec<RawKeymapEntry>,
    /// `Some` only for a failure (R-45-2/R-45-3); never set together with a non-empty `entries`.
    pub parse_error: Option<KeymapParseError>,
}

/// General runtime and operational options configured in `[general]` of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneralConfig {
    pub confirm_delete: bool,
    pub delete_to_trash: bool,
    pub dirs_first: bool,
    pub natural_sort: bool,
    pub scroll_offset: usize,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            confirm_delete: true,
            delete_to_trash: true,
            dirs_first: false,
            natural_sort: true,
            scroll_offset: 2,
        }
    }
}

/// Icon display mode configured in `[layout]` of `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconTheme {
    /// Nerd Font icons with filetype colors (recommended, default)
    #[default]
    Nerd,
    /// Standard Unicode emojis (📁, 📄, 📦, etc.)
    Unicode,
    /// ASCII-only markers ([-], [/], *, etc.)
    Ascii,
    /// Do not display icons
    None,
}

impl IconTheme {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "nerd" | "nerdfont" => Self::Nerd,
            "unicode" | "emoji" => Self::Unicode,
            "ascii" => Self::Ascii,
            "none" | "off" | "false" => Self::None,
            _ => Self::Nerd,
        }
    }
}

/// UI layout options configured in `[layout]` of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutConfig {
    pub tree_width_percent: u16,
    pub min_col_width: usize,
    pub time_format: String,
    pub icons: IconTheme,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            tree_width_percent: 24,
            min_col_width: 24,
            time_format: "%Y/%m/%d %H:%M".to_string(),
            icons: IconTheme::Nerd,
        }
    }
}

/// Transfer backend mode configured in `[transfer]` of `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferBackend {
    /// Use native engine for small transfers; auto-switch to external backend above threshold.
    #[default]
    Auto,
    /// Always use the built-in Rust parallel + Win32 `CopyFileExW` engine.
    Native,
    /// Always use Windows built-in `robocopy.exe` (`/MT` + `/J`).
    Robocopy,
    /// Always use FastCopy (`fcp.exe` / `FastCopy.exe`), falling back to `Native` if missing.
    FastCopy,
}

impl TransferBackend {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "native" | "builtin" | "internal" => Self::Native,
            "robocopy" | "robo" => Self::Robocopy,
            "fastcopy" | "fcp" => Self::FastCopy,
            _ => Self::Auto,
        }
    }
}

/// Which external backend `TransferBackend::Auto` delegates to for large/bulk transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExternalTransferTool {
    #[default]
    Robocopy,
    FastCopy,
}

impl ExternalTransferTool {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fastcopy" | "fcp" => Self::FastCopy,
            "robocopy" | "robo" => Self::Robocopy,
            _ => Self::Robocopy,
        }
    }
}

/// High-speed copy/move configuration in `[transfer]` of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferConfig {
    pub backend: TransferBackend,
    pub threads: usize,
    pub unbuffered_threshold_mb: u64,
    pub fsync_on_new_file: bool,
    pub fastcopy_path: Option<String>,
    pub auto_external_backend: ExternalTransferTool,
    pub auto_threshold_files: usize,
    pub auto_threshold_mb: u64,
}

impl Default for TransferConfig {
    fn default() -> Self {
        Self {
            backend: TransferBackend::Auto,
            threads: 8,
            unbuffered_threshold_mb: 16,
            fsync_on_new_file: false,
            fastcopy_path: None,
            auto_external_backend: ExternalTransferTool::Robocopy,
            auto_threshold_files: 500,
            auto_threshold_mb: 512,
        }
    }
}

/// Windows Terminal split-pane routing mode configured in `[pane]` of `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneMode {
    /// Split only when triggered manually (`Ctrl+\`, `--split`, or `tfp` in an existing pane).
    #[default]
    Manual,
    /// Auto-split on the first view/edit/script action inside Windows Terminal when wide enough.
    Auto,
    /// Disable split-pane routing completely.
    Off,
}

impl PaneMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "manual" => Self::Manual,
            "off" | "none" | "false" => Self::Off,
            _ => Self::Manual,
        }
    }
}

/// Split direction for Windows Terminal companion pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneDirection {
    /// Split left / right (`wt.exe split-pane -V`).
    #[default]
    Vertical,
    /// Split top / bottom (`wt.exe split-pane -H`).
    Horizontal,
    /// Vertical when terminal width >= `min_auto_split_width`, otherwise Horizontal.
    Auto,
}

impl PaneDirection {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "vertical" | "v" | "right" | "lr" => Self::Vertical,
            "horizontal" | "h" | "bottom" | "tb" => Self::Horizontal,
            "auto" => Self::Auto,
            _ => Self::Vertical,
        }
    }
}

/// Windows Terminal companion split-pane configuration in `[pane]` of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneConfig {
    pub mode: PaneMode,
    pub direction: PaneDirection,
    pub size_percent: u16,
    pub min_auto_split_width: u16,
    pub close_on_exit: bool,
    pub live_preview: bool,
    pub route_viewer: bool,
    pub route_editors: bool,
    pub route_scripts: bool,
}

impl Default for PaneConfig {
    fn default() -> Self {
        Self {
            mode: PaneMode::Manual,
            direction: PaneDirection::Vertical,
            size_percent: 55,
            min_auto_split_width: 120,
            close_on_exit: true,
            live_preview: false,
            route_viewer: true,
            route_editors: true,
            route_scripts: true,
        }
    }
}

/// Image preview protocol configured in `[viewer]` of `config.toml` (powered by `chafa.exe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageProtocol {
    /// Use Sixel on Windows Terminal (`WT_SESSION`), Symbols elsewhere.
    #[default]
    Auto,
    /// Force Sixel graphics (`chafa --format=sixels`).
    Sixel,
    /// Force Unicode/ANSI symbols (`chafa --format=symbols`).
    Symbols,
    /// Disable built-in image preview.
    Off,
}

impl ImageProtocol {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "sixel" | "sixels" => Self::Sixel,
            "symbol" | "symbols" | "ansi" => Self::Symbols,
            "off" | "none" | "false" => Self::Off,
            _ => Self::Auto,
        }
    }
}

/// Built-in image viewer options configured in `[viewer]` of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewerConfig {
    pub image_protocol: ImageProtocol,
    pub max_image_mb: u64,
    pub chafa_path: Option<String>,
}

impl Default for ViewerConfig {
    fn default() -> Self {
        Self {
            image_protocol: ImageProtocol::Auto,
            max_image_mb: 50,
            chafa_path: None,
        }
    }
}

/// File & folder properties editor backend configured in `[properties]` of `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PropertiesTool {
    /// Open Windows native Properties dialog (`SHObjectProperties`) in a detached helper process.
    #[default]
    Shell,
    /// Launch a user-configured external program (`custom_program`, `custom_args`, `custom_is_gui`).
    Custom,
}

impl PropertiesTool {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "custom" | "external" => Self::Custom,
            "shell" | "windows" | "native" | "default" => Self::Shell,
            _ => Self::Shell,
        }
    }
}

/// Single-item file & folder properties configuration in `[properties]` of `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertiesConfig {
    pub tool: PropertiesTool,
    pub custom_program: Option<String>,
    pub custom_args: Vec<String>,
    pub custom_is_gui: bool,
}

impl Default for PropertiesConfig {
    fn default() -> Self {
        Self {
            tool: PropertiesTool::Shell,
            custom_program: None,
            custom_args: vec!["{path}".to_string()],
            custom_is_gui: true,
        }
    }
}

/// One `[[external_apps]]` entry as written in `config.toml`, before key-chord validation
/// (that happens in `external_apps::merge_user_apps`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawExternalApp {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub args_for_file: Option<Vec<String>>,
    pub key_chord: Option<String>,
    pub is_gui: bool,
}

/// Everything read from `config.toml` in one go (R-917-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigTomlLoadResult {
    pub keymap: KeymapRawLoadResult,
    pub ui_theme: UiThemeRaw,
    pub theme: Theme,
    pub general: GeneralConfig,
    pub layout: LayoutConfig,
    pub transfer: TransferConfig,
    pub pane: PaneConfig,
    pub viewer: ViewerConfig,
    pub properties: PropertiesConfig,
    pub external_apps: Vec<RawExternalApp>,
    /// Human-readable notes about `[[external_apps]]` entries that were skipped.
    pub external_apps_errors: Vec<String>,
}

impl Default for ConfigTomlLoadResult {
    fn default() -> Self {
        Self {
            keymap: KeymapRawLoadResult::default(),
            ui_theme: UiThemeRaw::Missing,
            theme: Theme::default(),
            general: GeneralConfig::default(),
            layout: LayoutConfig::default(),
            transfer: TransferConfig::default(),
            pane: PaneConfig::default(),
            viewer: ViewerConfig::default(),
            properties: PropertiesConfig::default(),
            external_apps: Vec::new(),
            external_apps_errors: Vec::new(),
        }
    }
}

/// R-917-5 (2): the whole file is unreadable; the theme falls back with the keymap.
fn whole_file_failure(message: String, line: Option<u32>) -> ConfigTomlLoadResult {
    ConfigTomlLoadResult {
        keymap: KeymapRawLoadResult {
            entries: Vec::new(),
            parse_error: Some(KeymapParseError {
                message,
                line,
                whole_file: true,
            }),
        },
        ui_theme: UiThemeRaw::Missing,
        theme: Theme::default(),
        general: GeneralConfig::default(),
        layout: LayoutConfig::default(),
        transfer: TransferConfig::default(),
        pane: PaneConfig::default(),
        viewer: ViewerConfig::default(),
        properties: PropertiesConfig::default(),
        external_apps: Vec::new(),
        external_apps_errors: Vec::new(),
    }
}

fn string_array(value: Option<&toml::Value>) -> Option<Vec<String>> {
    value?
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// Reads the `[[external_apps]]` array of tables. Entries without a `name` and `program`
/// string are skipped and reported; other fields fall back to empty / `false`.
fn parse_external_apps(table: &toml::value::Table) -> (Vec<RawExternalApp>, Vec<String>) {
    let mut apps = Vec::new();
    let mut errors = Vec::new();
    let Some(value) = table.get("external_apps") else {
        return (apps, errors);
    };
    let Some(items) = value.as_array() else {
        errors.push("external_apps must be an array of tables ([[external_apps]])".to_string());
        return (apps, errors);
    };
    for (i, item) in items.iter().enumerate() {
        let Some(t) = item.as_table() else {
            errors.push(format!("external_apps #{}: not a table", i + 1));
            continue;
        };
        let name = t.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let program = t
            .get("program")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty() || program.is_empty() {
            errors.push(format!(
                "external_apps #{}: `name` and `program` are required",
                i + 1
            ));
            continue;
        }
        let args = match t.get("args") {
            None => Vec::new(),
            Some(v) => match string_array(Some(v)) {
                Some(a) => a,
                None => {
                    errors.push(format!(
                        "external_apps \"{name}\": `args` must be an array of strings"
                    ));
                    continue;
                }
            },
        };
        apps.push(RawExternalApp {
            name: name.to_string(),
            program: program.to_string(),
            args,
            args_for_file: string_array(t.get("args_for_file")),
            key_chord: t
                .get("key_chord")
                .or_else(|| t.get("key"))
                .and_then(|v| v.as_str())
                .map(str::to_string),
            is_gui: t.get("is_gui").and_then(|v| v.as_bool()).unwrap_or(false),
        });
    }
    (apps, errors)
}

/// Recovers a 1-based line number from a `toml::de::Error`'s byte-offset span
/// (SHOULD-121 / R-45-2), when one is available.
fn line_number_from_span(err: &toml::de::Error, text: &str) -> Option<u32> {
    let span = err.span()?;
    let offset = span.start.min(text.len());
    Some(text[..offset].matches('\n').count() as u32 + 1)
}

/// The top-level `ui_theme` as it is, unjudged (R-917-3).
fn raw_ui_theme(table: &toml::value::Table) -> UiThemeRaw {
    match table.get("ui_theme") {
        None => UiThemeRaw::Missing,
        Some(toml::Value::String(s)) => UiThemeRaw::Str(s.clone()),
        Some(_) => UiThemeRaw::WrongType,
    }
}

pub fn load(path: &Path) -> ConfigTomlLoadResult {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return ConfigTomlLoadResult::default(),
        Err(e) => return whole_file_failure(e.to_string(), None),
    };

    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => return whole_file_failure(e.to_string(), None),
    };
    // A leading UTF-8 BOM (a legacy Notepad artifact) must not make an
    // otherwise-valid file look corrupt.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);

    let value: toml::Value = match text.parse() {
        Ok(v) => v,
        Err(e) => return whole_file_failure(e.to_string(), line_number_from_span(&e, text)),
    };

    let Some(table) = value.as_table() else {
        return ConfigTomlLoadResult::default();
    };
    let ui_theme = raw_ui_theme(table);

    let mut theme = match table.get("theme") {
        Some(toml::Value::Table(theme_table)) => {
            let preset = theme_table
                .get("preset")
                .or_else(|| theme_table.get("name"))
                .or_else(|| theme_table.get("theme"))
                .and_then(|v| v.as_str());
            if let Some(preset_name) = preset {
                Theme::from_preset(preset_name)
            } else {
                default_theme_from_ui_theme(&ui_theme)
            }
        }
        Some(toml::Value::String(preset_name)) => Theme::from_preset(preset_name),
        _ => default_theme_from_ui_theme(&ui_theme),
    };

    if let Some(toml::Value::Table(colors_table)) = table.get("colors") {
        let mut custom = CustomColors::default();
        for (key, val) in colors_table {
            if let toml::Value::String(s) = val {
                match key.as_str() {
                    "bg" | "background" => custom.bg = Some(s.clone()),
                    "border" => custom.border = Some(s.clone()),
                    "border_inactive" => custom.border_inactive = Some(s.clone()),
                    "cursor_fg" => custom.cursor_fg = Some(s.clone()),
                    "cursor_bg" => custom.cursor_bg = Some(s.clone()),
                    "folder" => custom.folder = Some(s.clone()),
                    "file" => custom.file = Some(s.clone()),
                    "symlink" => custom.symlink = Some(s.clone()),
                    "executable" => custom.executable = Some(s.clone()),
                    "selected" | "selected_mark" => custom.selected = Some(s.clone()),
                    "status_bar_fg" => custom.status_bar_fg = Some(s.clone()),
                    "status_bar_bg" => custom.status_bar_bg = Some(s.clone()),
                    "menu_bar_active_fg" => custom.menu_bar_active_fg = Some(s.clone()),
                    "menu_bar_active_bg" => custom.menu_bar_active_bg = Some(s.clone()),
                    "tree_current" => custom.tree_current = Some(s.clone()),
                    "tree_cursor" => custom.tree_cursor = Some(s.clone()),
                    _ => {}
                }
            }
        }
        theme.apply_overrides(&custom);
    }

    let mut general = GeneralConfig::default();
    if let Some(toml::Value::Table(gen_table)) = table.get("general") {
        if let Some(toml::Value::Boolean(b)) = gen_table.get("confirm_delete") {
            general.confirm_delete = *b;
        }
        if let Some(toml::Value::Boolean(b)) = gen_table.get("delete_to_trash") {
            general.delete_to_trash = *b;
        }
        if let Some(toml::Value::Boolean(b)) = gen_table.get("dirs_first") {
            general.dirs_first = *b;
        }
        if let Some(toml::Value::Boolean(b)) = gen_table.get("natural_sort") {
            general.natural_sort = *b;
        }
        if let Some(toml::Value::Integer(i)) = gen_table.get("scroll_offset") {
            if *i >= 0 {
                general.scroll_offset = (*i as usize).min(20);
            }
        }
    }

    let mut layout = LayoutConfig::default();
    if let Some(toml::Value::Table(lay_table)) = table.get("layout") {
        if let Some(toml::Value::Integer(i)) = lay_table.get("tree_width_percent") {
            if (10..=50).contains(i) {
                layout.tree_width_percent = *i as u16;
            }
        }
        if let Some(toml::Value::Integer(i)) = lay_table.get("min_col_width") {
            if (10..=80).contains(i) {
                layout.min_col_width = *i as usize;
            }
        }
        if let Some(toml::Value::String(s)) = lay_table.get("time_format") {
            if !s.trim().is_empty() {
                layout.time_format = s.clone();
            }
        }
        if let Some(val) = lay_table.get("icons") {
            match val {
                toml::Value::String(s) => layout.icons = IconTheme::parse(s),
                toml::Value::Boolean(b) => {
                    layout.icons = if *b { IconTheme::Nerd } else { IconTheme::None }
                }
                _ => {}
            }
        }
    }

    let mut transfer = TransferConfig::default();
    if let Some(toml::Value::Table(tr_table)) = table.get("transfer") {
        if let Some(toml::Value::String(s)) = tr_table.get("backend") {
            transfer.backend = TransferBackend::parse(s);
        }
        if let Some(toml::Value::Integer(i)) = tr_table.get("threads") {
            if (1..=32).contains(i) {
                transfer.threads = *i as usize;
            }
        }
        if let Some(toml::Value::Integer(i)) = tr_table.get("unbuffered_threshold_mb") {
            if *i >= 0 {
                transfer.unbuffered_threshold_mb = *i as u64;
            }
        }
        if let Some(toml::Value::Boolean(b)) = tr_table.get("fsync_on_new_file") {
            transfer.fsync_on_new_file = *b;
        }
        if let Some(toml::Value::String(s)) = tr_table.get("fastcopy_path") {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                transfer.fastcopy_path = Some(trimmed.to_string());
            }
        }
        if let Some(toml::Value::String(s)) = tr_table.get("auto_external_backend") {
            transfer.auto_external_backend = ExternalTransferTool::parse(s);
        }
        if let Some(toml::Value::Integer(i)) = tr_table.get("auto_threshold_files") {
            if *i >= 1 {
                transfer.auto_threshold_files = *i as usize;
            }
        }
        if let Some(toml::Value::Integer(i)) = tr_table.get("auto_threshold_mb") {
            if *i >= 1 {
                transfer.auto_threshold_mb = *i as u64;
            }
        }
    }

    let mut pane = PaneConfig::default();
    if let Some(toml::Value::Table(p_table)) = table.get("pane") {
        if let Some(toml::Value::String(s)) = p_table.get("mode") {
            pane.mode = PaneMode::parse(s);
        }
        if let Some(toml::Value::String(s)) = p_table.get("direction") {
            pane.direction = PaneDirection::parse(s);
        }
        if let Some(toml::Value::Integer(i)) = p_table.get("size_percent") {
            if (20..=80).contains(i) {
                pane.size_percent = *i as u16;
            }
        }
        if let Some(toml::Value::Integer(i)) = p_table.get("min_auto_split_width") {
            if (60..=400).contains(i) {
                pane.min_auto_split_width = *i as u16;
            }
        }
        if let Some(toml::Value::Boolean(b)) = p_table.get("close_on_exit") {
            pane.close_on_exit = *b;
        }
        if let Some(toml::Value::Boolean(b)) = p_table.get("live_preview") {
            pane.live_preview = *b;
        }
        if let Some(toml::Value::Boolean(b)) = p_table.get("route_viewer") {
            pane.route_viewer = *b;
        }
        if let Some(toml::Value::Boolean(b)) = p_table.get("route_editors") {
            pane.route_editors = *b;
        }
        if let Some(toml::Value::Boolean(b)) = p_table.get("route_scripts") {
            pane.route_scripts = *b;
        }
    }

    let mut viewer = ViewerConfig::default();
    if let Some(toml::Value::Table(v_table)) = table.get("viewer") {
        if let Some(toml::Value::String(s)) = v_table.get("image_protocol") {
            viewer.image_protocol = ImageProtocol::parse(s);
        }
        if let Some(toml::Value::Integer(i)) = v_table.get("max_image_mb") {
            if (1..=512).contains(i) {
                viewer.max_image_mb = *i as u64;
            }
        }
        if let Some(toml::Value::String(s)) = v_table.get("chafa_path") {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                viewer.chafa_path = Some(trimmed.to_string());
            }
        }
    }

    let mut properties = PropertiesConfig::default();
    if let Some(toml::Value::Table(pr_table)) = table.get("properties") {
        if let Some(toml::Value::String(s)) = pr_table.get("tool") {
            properties.tool = PropertiesTool::parse(s);
        }
        if let Some(toml::Value::String(s)) = pr_table.get("custom_program") {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                properties.custom_program = Some(trimmed.to_string());
            }
        }
        if let Some(args) = string_array(pr_table.get("custom_args")) {
            properties.custom_args = args;
        }
        if let Some(toml::Value::Boolean(b)) = pr_table.get("custom_is_gui") {
            properties.custom_is_gui = *b;
        }
    }

    let keymap = match (table.get("input_keymap_custom"), table.get("keymap")) {
        (None, None) => KeymapRawLoadResult::default(),
        (legacy, modern) => {
            let mut entries_map = std::collections::BTreeMap::new();
            let mut has_type_error = false;
            let mut error_table_name = "input_keymap_custom";

            if let Some(val) = legacy {
                match val {
                    toml::Value::Table(t) => {
                        for (k, v) in t {
                            entries_map.insert(k.clone(), v.as_str().map(|s| s.to_string()));
                        }
                    }
                    _ => {
                        has_type_error = true;
                        error_table_name = "input_keymap_custom";
                    }
                }
            }

            if let Some(val) = modern {
                match val {
                    toml::Value::Table(t) => {
                        for (k, v) in t {
                            // [keymap] takes precedence over legacy [input_keymap_custom]
                            entries_map.insert(k.clone(), v.as_str().map(|s| s.to_string()));
                        }
                        has_type_error = false;
                    }
                    _ => {
                        has_type_error = true;
                        error_table_name = "keymap";
                    }
                }
            }

            if has_type_error {
                KeymapRawLoadResult {
                    entries: Vec::new(),
                    parse_error: Some(KeymapParseError {
                        message: format!("{error_table_name} must be a table"),
                        line: None,
                        whole_file: false,
                    }),
                }
            } else {
                let entries = entries_map
                    .into_iter()
                    .map(|(action_id, value)| RawKeymapEntry { action_id, value })
                    .collect();
                KeymapRawLoadResult {
                    entries,
                    parse_error: None,
                }
            }
        }
    };
    let (external_apps, external_apps_errors) = parse_external_apps(table);
    ConfigTomlLoadResult {
        keymap,
        ui_theme,
        theme,
        general,
        layout,
        transfer,
        pane,
        viewer,
        properties,
        external_apps,
        external_apps_errors,
    }
}

fn default_theme_from_ui_theme(ui_theme: &UiThemeRaw) -> Theme {
    match ui_theme {
        UiThemeRaw::Str(s) => Theme::from_preset(s),
        _ => Theme::preset_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_external_apps_and_reports_invalid_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            r#"
[[external_apps]]
name = "Notepad++"
program = "notepad++.exe"
args = ["{path}"]
key_chord = "Ctrl+Alt+N"
is_gui = true

[[external_apps]]
name = "No program"

[[external_apps]]
name = "Bad args"
program = "x.exe"
args = "not-an-array"

[[external_apps]]
name = "Minimal"
program = "y.exe"
"#,
        )
        .unwrap();

        let r = load(&path);
        assert_eq!(
            r.external_apps,
            vec![
                RawExternalApp {
                    name: "Notepad++".into(),
                    program: "notepad++.exe".into(),
                    args: vec!["{path}".into()],
                    args_for_file: None,
                    key_chord: Some("Ctrl+Alt+N".into()),
                    is_gui: true,
                },
                RawExternalApp {
                    name: "Minimal".into(),
                    program: "y.exe".into(),
                    ..Default::default()
                },
            ]
        );
        assert_eq!(r.external_apps_errors.len(), 2);
        assert_eq!(r.keymap.parse_error, None);
    }

    fn sorted(mut entries: Vec<RawKeymapEntry>) -> Vec<RawKeymapEntry> {
        entries.sort_by(|a, b| a.action_id.cmp(&b.action_id));
        entries
    }

    // R-45-1/AC-61 (i): a missing config.toml is normal -- empty entries, no
    // error, and (implicitly) no file is created by `load` itself.
    #[test]
    fn missing_file_returns_empty_entries_and_no_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let r = load(&path).keymap;

        assert_eq!(r.entries, Vec::new());
        assert!(r.parse_error.is_none());
        assert!(!path.exists(), "load must never create config.toml");
    }

    // R-45-3/AC-61 (ii): a TOML syntax error never renames/backs up/rewrites
    // the file -- unlike navigation.rs/ui_state.rs there is no `.bak` here.
    #[test]
    fn syntax_error_yields_a_parse_error_and_leaves_the_file_byte_for_byte_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let bad = "this is = = not toml [[[";
        fs::write(&path, bad).unwrap();

        let r = load(&path).keymap;

        assert_eq!(r.entries, Vec::new());
        assert!(r.parse_error.is_some());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            bad,
            "config.toml must be byte-for-byte unchanged"
        );
        assert!(
            !dir.path().join("config.toml.bak").exists(),
            "no backup file is ever created for config.toml"
        );
    }

    // R-45-2: a line number is recovered for a syntax error later in the file.
    #[test]
    fn syntax_error_reports_a_1_based_line_number_when_recoverable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        // Line 1 is valid; line 3 breaks (unterminated table header).
        fs::write(&path, "ui_show_hidden = false\n\n[input_keymap_custom\n").unwrap();

        let r = load(&path).keymap;

        let err = r.parse_error.expect("must be a parse error");
        assert!(
            err.line.is_some(),
            "a line number must be recoverable for this error: {err:?}"
        );
        assert!(!err.message.is_empty());
    }

    // R-45-4 (ii)/MUST-86: `input_keymap_custom` present but not a table is a
    // whole-file failure, distinct from a per-element issue.
    #[test]
    fn input_keymap_custom_that_is_not_a_table_is_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "input_keymap_custom = \"not a table\"\n").unwrap();

        let r = load(&path).keymap;

        assert_eq!(r.entries, Vec::new());
        assert!(r.parse_error.is_some());
    }

    // R-45: a config.toml with no input_keymap_custom table at all is fine
    // (empty overrides, no error) -- comments/unrelated settings are ignored.
    #[test]
    fn a_config_with_no_input_keymap_custom_table_yields_empty_entries_without_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "# a comment\nsome_future_setting = 1\n").unwrap();

        let r = load(&path).keymap;

        assert_eq!(r.entries, Vec::new());
        assert!(r.parse_error.is_none());
    }

    // R-45: every key of the table becomes one raw entry, string values kept
    // verbatim (no grammar/known-id validation performed here, MUST-86).
    #[test]
    fn valid_string_entries_are_returned_verbatim_unvalidated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "ui_show_hidden = false\n\n[input_keymap_custom]\ntoggle_hidden = \"Ctrl+Alt+H\"\nundo = \"Ctrl+Z\"\n",
        )
        .unwrap();

        let r = load(&path).keymap;

        assert!(r.parse_error.is_none());
        assert_eq!(
            sorted(r.entries),
            sorted(vec![
                RawKeymapEntry {
                    action_id: "toggle_hidden".into(),
                    value: Some("Ctrl+Alt+H".into())
                },
                // "undo" is not one of the 34 known action ids -- MUST-86: this
                // module does NOT filter it out, that is keymap-validate.ts's job.
                RawKeymapEntry {
                    action_id: "undo".into(),
                    value: Some("Ctrl+Z".into())
                },
            ])
        );
    }

    // AC-62 (iv)/MUST-86 (iv): a non-string value (e.g. `sort_menu = 123`)
    // becomes `value: None`, not a whole-file failure.
    #[test]
    fn a_non_string_value_becomes_value_none_without_failing_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[input_keymap_custom]\nsort_menu = 123\ntoggle_time = \"Ctrl+Alt+T\"\n",
        )
        .unwrap();

        let r = load(&path).keymap;

        assert!(r.parse_error.is_none());
        assert_eq!(
            sorted(r.entries),
            sorted(vec![
                RawKeymapEntry {
                    action_id: "sort_menu".into(),
                    value: None
                },
                RawKeymapEntry {
                    action_id: "toggle_time".into(),
                    value: Some("Ctrl+Alt+T".into())
                },
            ])
        );
    }

    // R-31: an empty string is a perfectly valid value (disables the action)
    // -- it is NOT the same as a non-string value, and must round-trip as
    // `Some("")`, not `None`.
    #[test]
    fn an_empty_string_value_is_kept_as_some_empty_string_not_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[input_keymap_custom]\nhelp_keymap = \"\"\n").unwrap();

        let r = load(&path).keymap;

        assert_eq!(
            r.entries,
            vec![RawKeymapEntry {
                action_id: "help_keymap".into(),
                value: Some(String::new())
            }]
        );
    }

    // Non-UTF-8 bytes are a parse failure too (SHOULD-121), like navigation.rs.
    #[test]
    fn non_utf8_bytes_are_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let bytes: Vec<u8> = vec![0xff, 0xfe, 0x00, 0xc3, 0x28, 0xa0, 0xa1];
        fs::write(&path, &bytes).unwrap();

        let r = load(&path).keymap;

        assert_eq!(r.entries, Vec::new());
        assert!(r.parse_error.is_some());
        assert_eq!(
            fs::read(&path).unwrap(),
            bytes,
            "config.toml must be byte-for-byte unchanged"
        );
    }

    // SHOULD-121: a non-NotFound I/O error (e.g. the path is a directory) is
    // also a parse error, with no line number available.
    #[test]
    fn a_non_notfound_io_error_is_a_parse_error_with_no_line_number() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::create_dir(&path).unwrap();

        let r = load(&path).keymap;

        let err = r
            .parse_error
            .expect("a directory at the path must be reported as a parse error");
        assert!(err.line.is_none());
    }

    // Regression (§19 第14回 "参考(非ブロッカー)": UTF-8 BOM'd config.toml, a
    // legacy Notepad artifact, must not be treated as corrupt.
    #[test]
    fn a_leading_utf8_bom_does_not_make_a_valid_file_a_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"[input_keymap_custom]\ntoggle_hidden = \"Ctrl+Alt+H\"\n");
        fs::write(&path, &bytes).unwrap();

        let r = load(&path).keymap;

        assert!(
            r.parse_error.is_none(),
            "a BOM-prefixed valid config.toml must still load: {r:?}"
        );
        assert_eq!(
            r.entries,
            vec![RawKeymapEntry {
                action_id: "toggle_hidden".into(),
                value: Some("Ctrl+Alt+H".into())
            }]
        );
    }

    // AC-63/AC-630 (MUST-92): `config.toml`'s content AND mtime are
    // byte-for-byte unchanged by loading it -- config/config_toml.rs is a
    // read-only path (R-77-4/R-53). Repeated loads must not touch the file
    // either.
    #[test]
    fn ac63_ac630_load_never_modifies_config_tomls_content_or_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original =
            "# a hand-edited config.toml\nui_show_hidden = false\n\n[input_keymap_custom]\ntoggle_hidden = \"Ctrl+Alt+H\"\n";
        fs::write(&path, original).unwrap();
        let mtime_before = fs::metadata(&path).unwrap().modified().unwrap();

        load(&path);
        load(&path);

        let mtime_after = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original,
            "content must be byte-for-byte unchanged"
        );
        assert_eq!(
            mtime_before, mtime_after,
            "mtime must be unchanged (no write ever happens)"
        );
        let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(
            entries.len(),
            1,
            "load must never create a sibling file (no .bak, no .tmp)"
        );
    }

    #[test]
    fn loads_theme_preset_and_color_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let content = r##"
[theme]
preset = "nord"

[colors]
border = "#FF0000"
folder = "green"
"##;
        fs::write(&path, content).unwrap();

        let r = load(&path);
        assert_eq!(r.theme.border, ratatui::style::Color::Rgb(255, 0, 0));
        assert_eq!(r.theme.folder, ratatui::style::Color::Green);
        // Untouched colors in theme should match nord preset
        assert_eq!(r.theme.cursor_fg, ratatui::style::Color::Rgb(46, 52, 64));
    }

    #[test]
    fn falls_back_to_light_preset_when_legacy_ui_theme_is_light() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "ui_theme = \"light\"\n").unwrap();

        let r = load(&path);
        assert_eq!(r.theme, Theme::preset_light());
    }

    #[test]
    fn loads_general_and_layout_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let content = r#"
[general]
confirm_delete = false
delete_to_trash = false
dirs_first = false
natural_sort = false
scroll_offset = 4

[layout]
tree_width_percent = 30
min_col_width = 35
time_format = "%Y-%m-%d %H:%M"
icons = "unicode"
"#;
        fs::write(&path, content).unwrap();

        let r = load(&path);
        assert!(!r.general.confirm_delete);
        assert!(!r.general.delete_to_trash);
        assert!(!r.general.dirs_first);
        assert!(!r.general.natural_sort);
        assert_eq!(r.general.scroll_offset, 4);

        assert_eq!(r.layout.tree_width_percent, 30);
        assert_eq!(r.layout.min_col_width, 35);
        assert_eq!(r.layout.time_format, "%Y-%m-%d %H:%M");
        assert_eq!(r.layout.icons, IconTheme::Unicode);
    }

    #[test]
    fn loads_transfer_config_and_defaults_to_auto() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "").unwrap();
        let def = load(&path);
        assert_eq!(def.transfer.backend, TransferBackend::Auto);
        assert_eq!(def.transfer.threads, 8);
        assert_eq!(def.transfer.unbuffered_threshold_mb, 16);
        assert!(!def.transfer.fsync_on_new_file);
        assert_eq!(
            def.transfer.auto_external_backend,
            ExternalTransferTool::Robocopy
        );
        assert_eq!(def.transfer.auto_threshold_files, 500);
        assert_eq!(def.transfer.auto_threshold_mb, 512);

        let custom = r#"
[transfer]
backend = "fastcopy"
threads = 16
unbuffered_threshold_mb = 32
fsync_on_new_file = true
fastcopy_path = "C:\\Tools\\fcp.exe"
auto_external_backend = "fastcopy"
auto_threshold_files = 200
auto_threshold_mb = 256
"#;
        fs::write(&path, custom).unwrap();
        let r = load(&path);
        assert_eq!(r.transfer.backend, TransferBackend::FastCopy);
        assert_eq!(r.transfer.threads, 16);
        assert_eq!(r.transfer.unbuffered_threshold_mb, 32);
        assert!(r.transfer.fsync_on_new_file);
        assert_eq!(
            r.transfer.fastcopy_path.as_deref(),
            Some(r"C:\Tools\fcp.exe")
        );
        assert_eq!(
            r.transfer.auto_external_backend,
            ExternalTransferTool::FastCopy
        );
        assert_eq!(r.transfer.auto_threshold_files, 200);
        assert_eq!(r.transfer.auto_threshold_mb, 256);
    }

    #[test]
    fn loads_pane_config_and_defaults_to_manual() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "").unwrap();
        let def = load(&path);
        assert_eq!(def.pane.mode, PaneMode::Manual);
        assert_eq!(def.pane.direction, PaneDirection::Vertical);
        assert_eq!(def.pane.size_percent, 55);
        assert_eq!(def.pane.min_auto_split_width, 120);
        assert!(def.pane.close_on_exit);
        assert!(!def.pane.live_preview);
        assert!(def.pane.route_viewer);
        assert!(def.pane.route_editors);
        assert!(def.pane.route_scripts);

        let custom = r#"
[pane]
mode = "auto"
direction = "horizontal"
size_percent = 45
min_auto_split_width = 100
close_on_exit = false
live_preview = true
route_viewer = true
route_editors = false
route_scripts = true
"#;
        fs::write(&path, custom).unwrap();
        let r = load(&path);
        assert_eq!(r.pane.mode, PaneMode::Auto);
        assert_eq!(r.pane.direction, PaneDirection::Horizontal);
        assert_eq!(r.pane.size_percent, 45);
        assert_eq!(r.pane.min_auto_split_width, 100);
        assert!(!r.pane.close_on_exit);
        assert!(r.pane.live_preview);
        assert!(r.pane.route_viewer);
        assert!(!r.pane.route_editors);
        assert!(r.pane.route_scripts);
    }

    #[test]
    fn loads_viewer_config_with_chafa_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "").unwrap();
        let def = load(&path);
        assert_eq!(def.viewer.image_protocol, ImageProtocol::Auto);
        assert_eq!(def.viewer.max_image_mb, 50);
        assert_eq!(def.viewer.chafa_path, None);

        let custom = r#"
[viewer]
image_protocol = "symbols"
max_image_mb = 100
chafa_path = "C:\\Tools\\chafa.exe"
"#;
        fs::write(&path, custom).unwrap();
        let r = load(&path);
        assert_eq!(r.viewer.image_protocol, ImageProtocol::Symbols);
        assert_eq!(r.viewer.max_image_mb, 100);
        assert_eq!(r.viewer.chafa_path.as_deref(), Some(r"C:\Tools\chafa.exe"));
    }

    #[test]
    fn loads_properties_config_and_defaults_to_shell() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "").unwrap();
        let def = load(&path);
        assert_eq!(def.properties.tool, PropertiesTool::Shell);
        assert_eq!(def.properties.custom_program, None);
        assert_eq!(def.properties.custom_args, vec!["{path}".to_string()]);
        assert!(def.properties.custom_is_gui);

        let custom = r#"
[properties]
tool = "custom"
custom_program = "BulkFileChanger.exe"
custom_args = ["/file", "{path}", "{dir}"]
custom_is_gui = false
"#;
        fs::write(&path, custom).unwrap();
        let r = load(&path);
        assert_eq!(r.properties.tool, PropertiesTool::Custom);
        assert_eq!(
            r.properties.custom_program.as_deref(),
            Some("BulkFileChanger.exe")
        );
        assert_eq!(
            r.properties.custom_args,
            vec![
                "/file".to_string(),
                "{path}".to_string(),
                "{dir}".to_string()
            ]
        );
        assert!(!r.properties.custom_is_gui);
    }

    #[test]
    fn loads_keymap_alias_and_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let content = r#"
[input_keymap_custom]
open = "o"
exit = "q"

[keymap]
open = "Enter"
fuzzy_find = "Ctrl+P"
"#;
        fs::write(&path, content).unwrap();

        let r = load(&path);
        assert!(r.keymap.parse_error.is_none());
        let entries = sorted(r.keymap.entries);
        assert_eq!(
            entries,
            sorted(vec![
                RawKeymapEntry {
                    action_id: "open".into(),
                    value: Some("Enter".into())
                },
                RawKeymapEntry {
                    action_id: "exit".into(),
                    value: Some("q".into())
                },
                RawKeymapEntry {
                    action_id: "fuzzy_find".into(),
                    value: Some("Ctrl+P".into())
                },
            ])
        );
    }
}
