//! Opening files in the built-in viewer, the default app, or a configured external app.

use super::*;

impl AppState {
    pub fn trigger_external_app(&mut self, index: usize) {
        let Some(app) = self.external_apps.get(index).cloned() else {
            return;
        };
        let target = if app.is_builtin_explorer() {
            if self.is_remote() {
                self.status_message = "Explorer is only available for local folders".to_string();
                return;
            }
            match crate::external_apps::explorer_directory_target(&self.current_dir) {
                Ok(target) => target,
                Err(error) => {
                    self.status_message = error;
                    return;
                }
            }
        } else if self.focus_pane == FocusPane::Tree {
            if let Some(node) = self.tree_nodes.get(self.tree_cursor) {
                LaunchTarget::from_entry(&node.path, true, &self.current_dir)
            } else {
                LaunchTarget::from_current_dir(&self.current_dir)
            }
        } else if let Some(entry) = self.focused_entry() {
            LaunchTarget::from_entry(
                &entry.path,
                entry.entry_type == EntryType::Dir,
                &self.current_dir,
            )
        } else {
            LaunchTarget::from_current_dir(&self.current_dir)
        };

        let Some(exe) = resolve_executable(&app.program) else {
            self.status_message = format!(
                "Cannot launch '{}': executable '{}' not found in PATH",
                app.name, app.program
            );
            return;
        };

        let args = match build_args(&app, &target) {
            Ok(a) => a,
            Err(e) => {
                self.status_message = format!("Argument error for '{}': {e}", app.name);
                return;
            }
        };

        if app.is_gui {
            match crate::external_apps::spawn_gui_nonblocking(&exe, &args, &target.dir) {
                Ok(()) => {
                    self.status_message = format!("Launched {}", app.name);
                }
                Err(e) => {
                    self.status_message = e;
                }
            }
            return;
        }

        if self.pane.route_editors && self.ensure_companion_pane(false) {
            if let Some(host) = &self.pane_host {
                let is_shell = exe
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("pwsh") || s.eq_ignore_ascii_case("powershell"))
                    .unwrap_or(false)
                    && args.is_empty();
                let cmd = if is_shell {
                    crate::pane_ipc::protocol::PaneCommand::Shell {
                        working_dir: target.dir.to_string_lossy().into_owned(),
                        return_focus_direction: Some(host.return_focus_direction().to_string()),
                    }
                } else {
                    crate::pane_ipc::protocol::PaneCommand::Edit {
                        app_name: app.name.clone(),
                        exe: exe.to_string_lossy().into_owned(),
                        args: args.clone(),
                        working_dir: target.dir.to_string_lossy().into_owned(),
                        return_focus_direction: Some(host.return_focus_direction().to_string()),
                    }
                };
                if host.send(&cmd).is_ok() {
                    host.focus_companion();
                    self.status_message = format!("Opened '{}' in companion pane", app.name);
                    return;
                }
            }
        }

        self.pending_launch = Some(PendingExternalLaunch {
            app_name: app.name,
            exe,
            args,
            working_dir: target.dir,
            pause_on_exit: false,
        });
    }

    /// Opens the focused item (or Tree node) with the Windows default associated application.
    /// Remote files are downloaded to a temp folder first; remote folders are not supported.
    pub fn open_focused_with_default_app(&mut self) {
        let local_target: PathBuf = if self.focus_pane == FocusPane::Tree {
            let Some(node) = self.tree_nodes.get(self.tree_cursor) else {
                return;
            };
            if node.remote.is_some() {
                self.status_message =
                    "Open with Windows default app is not available for remote folders".to_string();
                return;
            }
            node.path.clone()
        } else if self.is_remote() {
            let Some(entry) = self.focused_entry().cloned() else {
                return;
            };
            if entry.entry_type == EntryType::Dir {
                self.status_message =
                    "Open with Windows default app is not available for remote folders".to_string();
                return;
            }
            let Some(session) = &self.remote_session else {
                return;
            };
            let remote_path = entry.path.to_string_lossy().into_owned();
            let temp_dir = std::env::temp_dir()
                .join("tuif-remote")
                .join(&session.profile.id);
            let _ = std::fs::create_dir_all(&temp_dir);
            let file_name = rpath::file_name(&remote_path);
            let local_temp =
                temp_dir.join(crate::remote::session::sanitize_windows_name(&file_name));
            if let Err(e) = session.download(&remote_path, &local_temp) {
                self.status_message = format!("Download failed: {e}");
                return;
            }
            local_temp
        } else if let Some(entry) = self.focused_entry() {
            entry.path.clone()
        } else {
            return;
        };

        let name = local_target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| local_target.to_string_lossy().into_owned());
        match crate::external_apps::open_with_default_app(&local_target) {
            Ok(()) => self.status_message = format!("Opened with Windows default app: {name}"),
            Err(e) => self.status_message = e,
        }
    }

    /// Opens the Properties editor for a single local file or folder.
    /// Aborts with a status message if multiple items are selected (prevents accidental bulk edits).
    pub fn open_properties(&mut self) {
        let target = if self.focus_pane == FocusPane::Tree {
            let Some(node) = self.tree_nodes.get(self.tree_cursor) else {
                return;
            };
            if node.remote.is_some() {
                self.status_message =
                    "Properties is only available for local files and folders".to_string();
                return;
            }
            LaunchTarget::from_entry(&node.path, true, &self.current_dir)
        } else {
            if self.is_remote() {
                self.status_message =
                    "Properties is only available for local files and folders".to_string();
                return;
            }
            if self.selected_paths.len() > 1 {
                self.status_message =
                    "Properties supports a single item only (clear selection or select 1 item)"
                        .to_string();
                return;
            }
            if self.selected_paths.len() == 1 {
                let p = self.selected_paths.iter().next().unwrap().clone();
                let is_dir = p.is_dir();
                LaunchTarget::from_entry(&p, is_dir, &self.current_dir)
            } else if let Some(entry) = self.focused_entry() {
                LaunchTarget::from_entry(
                    &entry.path,
                    entry.entry_type == EntryType::Dir,
                    &self.current_dir,
                )
            } else {
                self.status_message = "No item selected".to_string();
                return;
            }
        };

        let name = target
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| target.path.to_string_lossy().into_owned());

        match self.properties.tool {
            crate::config::config_toml::PropertiesTool::Shell => {
                match crate::external_apps::spawn_shell_properties_dialog(&target.path) {
                    Ok(()) => {
                        self.status_message = format!("Opened properties: {name}");
                    }
                    Err(e) => {
                        self.status_message = e;
                    }
                }
            }
            crate::config::config_toml::PropertiesTool::Custom => {
                let Some(program) = self
                    .properties
                    .custom_program
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                else {
                    self.status_message =
                        "Properties tool is 'custom', but [properties].custom_program is empty in config.toml"
                            .to_string();
                    return;
                };
                let Some(exe) = resolve_executable(&program) else {
                    self.status_message =
                        format!("Cannot open properties: executable '{program}' not found in PATH");
                    return;
                };
                let args = match crate::external_apps::build_custom_properties_args(
                    &self.properties.custom_args,
                    &target,
                ) {
                    Ok(a) => a,
                    Err(e) => {
                        self.status_message = format!("Properties argument error: {e}");
                        return;
                    }
                };
                if self.properties.custom_is_gui {
                    match crate::external_apps::spawn_gui_nonblocking(&exe, &args, &target.dir) {
                        Ok(()) => {
                            self.status_message = format!("Opened properties ({program}): {name}");
                        }
                        Err(e) => {
                            self.status_message = e;
                        }
                    }
                    return;
                }
                if self.pane.route_editors && self.ensure_companion_pane(false) {
                    if let Some(host) = &self.pane_host {
                        let cmd = crate::pane_ipc::protocol::PaneCommand::Edit {
                            app_name: format!("Properties ({program})"),
                            exe: exe.to_string_lossy().into_owned(),
                            args: args.clone(),
                            working_dir: target.dir.to_string_lossy().into_owned(),
                            return_focus_direction: Some(host.return_focus_direction().to_string()),
                        };
                        if host.send(&cmd).is_ok() {
                            host.focus_companion();
                            self.status_message =
                                format!("Opened properties ({program}) in companion pane");
                            return;
                        }
                    }
                }
                self.pending_launch = Some(PendingExternalLaunch {
                    app_name: format!("Properties ({program})"),
                    exe,
                    args,
                    working_dir: target.dir,
                    pause_on_exit: false,
                });
            }
        }
    }

    /// Opens the privilege selection popup (User / Administrator) for a local script.
    pub fn open_run_script_menu(&mut self) {
        if self.focus_pane != FocusPane::FileList || self.is_remote() {
            self.status_message =
                "Run script is only available for local .ps1, .bat, .cmd, and .py files"
                    .to_string();
            return;
        }
        let Some(entry) = self.focused_entry().cloned() else {
            return;
        };
        if entry.entry_type != EntryType::File
            || !crate::external_apps::is_runnable_script(&entry.path)
        {
            self.status_message =
                "Selected item is not a runnable script (.ps1, .bat, .cmd, .py)".to_string();
            return;
        }
        self.overlay = OverlayMode::RunScriptMenu {
            path: entry.path,
            cursor: 0,
        };
    }

    /// Executes a local script either inline as the standard user
    /// or in a newly elevated Administrator console window (UAC).
    pub fn execute_run_script(&mut self, path: &Path, as_admin: bool) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        if as_admin {
            match crate::external_apps::run_script_as_admin(path) {
                Ok(()) => {
                    self.status_message = format!("Launched as Administrator: {name}");
                }
                Err(e) => {
                    self.status_message = e;
                }
            }
        } else {
            match crate::external_apps::build_script_user_command(path) {
                Ok((exe, args, working_dir)) => {
                    if self.pane.route_scripts && self.ensure_companion_pane(true) {
                        if let Some(host) = &self.pane_host {
                            let cmd = crate::pane_ipc::protocol::PaneCommand::RunScript {
                                title: name.clone(),
                                exe: exe.to_string_lossy().into_owned(),
                                args: args.clone(),
                                working_dir: working_dir.to_string_lossy().into_owned(),
                            };
                            if host.send(&cmd).is_ok() {
                                self.status_message =
                                    format!("Running '{name}' in companion pane...");
                                return;
                            }
                        }
                    }
                    self.pending_launch = Some(PendingExternalLaunch {
                        app_name: name,
                        exe,
                        args,
                        working_dir,
                        pause_on_exit: true,
                    });
                }
                Err(e) => {
                    self.status_message = e;
                }
            }
        }
    }

    pub(in crate::app) fn open_in_viewer(&mut self, path: &Path) {
        if self.pane.route_viewer && self.ensure_companion_pane(true) {
            if let Some(host) = &self.pane_host {
                let cmd = crate::pane_ipc::protocol::PaneCommand::View {
                    path: path.to_string_lossy().into_owned(),
                };
                if host.send(&cmd).is_ok() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    self.last_live_preview_path = Some(path.to_path_buf());
                    self.status_message = format!("Viewing in companion pane: {name}");
                    return;
                }
            }
        }
        if crate::viewer::image::is_previewable_image(path) {
            self.open_image_viewer(path);
            return;
        }
        use std::io::Read;
        let ext = classify::extension_of(path);
        let mut sample = Vec::new();
        if let Ok(f) = std::fs::File::open(path) {
            let _ = f.take(65_536).read_to_end(&mut sample);
        }
        let kind = classify::decide_kind(ext.as_deref(), &sample);
        match kind {
            classify::ViewerKind::Text | classify::ViewerKind::Markdown => {
                match text::read_text(path) {
                    Ok(payload) => {
                        let is_markdown = kind == classify::ViewerKind::Markdown;
                        let raw_lines =
                            crate::viewer::highlight::highlight_with_bat(path, &payload.content);
                        let preview_lines = if is_markdown {
                            let width = self.term_width.saturating_sub(6).max(40) as usize;
                            crate::viewer::highlight::render_markdown_with_leaf(
                                &payload.content,
                                width,
                            )
                        } else {
                            None
                        };
                        let preview_mode = preview_lines.is_some();
                        let title = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Viewer")
                            .to_string();
                        self.overlay = OverlayMode::Viewer {
                            path: path.to_path_buf(),
                            title,
                            is_markdown,
                            preview_mode,
                            raw_lines,
                            preview_lines,
                            scroll_y: 0,
                            scroll_x: 0,
                            search_query: None,
                            search_input: None,
                            matching_lines: Vec::new(),
                            match_cursor: None,
                        };
                    }
                    Err(e) => {
                        self.status_message = format!("Cannot open in viewer: {e}");
                    }
                }
            }
            classify::ViewerKind::Image => {
                self.status_message = "Image preview is not supported in TUI viewer".to_string();
            }
            classify::ViewerKind::OsOpen => {
                self.status_message = "Binary files cannot be displayed in the built-in viewer (use external tools like bat)".to_string();
            }
        }
    }
}
