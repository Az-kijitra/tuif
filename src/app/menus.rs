//! Menu bar, action menu, and input prompt commits.

use super::*;

impl AppState {
    pub(super) fn execute_menubar_item(&mut self, cat_idx: usize, item_idx: usize) {
        match cat_idx {
            0 => {
                // File: Open in tuif, Open with Windows Default App, Run Script, New File, New Folder, Rename, Delete, Create ZIP, Extract ZIP, Properties, [External CUI tools...], Exit, Exit & Cd
                let ext_count = self.external_apps.len();
                match item_idx {
                    0 => self.execute_action(ActionId::Open),
                    1 => self.execute_action(ActionId::OpenDefault),
                    2 => self.execute_action(ActionId::RunScript),
                    3 => self.execute_action(ActionId::NewFile),
                    4 => self.execute_action(ActionId::NewFolder),
                    5 => self.execute_action(ActionId::Rename),
                    6 => self.execute_action(ActionId::Delete),
                    7 => self.execute_action(ActionId::ZipCreate),
                    8 => self.execute_action(ActionId::ZipExtract),
                    9 => self.execute_action(ActionId::Properties),
                    i if i >= 10 && i < 10 + ext_count => self.trigger_external_app(i - 10),
                    i if i == 10 + ext_count => self.execute_action(ActionId::Exit),
                    _ => self.execute_action(ActionId::ExitAndCd),
                }
            }
            1 => match item_idx {
                0 => self.execute_action(ActionId::Cut),
                1 => self.execute_action(ActionId::Copy),
                2 => self.execute_action(ActionId::Paste),
                3 => self.execute_action(ActionId::SelectAll),
                4 => self.execute_action(ActionId::ClearSelection),
                _ => self.execute_action(ActionId::Search),
            },
            2 => match item_idx {
                0 => self.execute_action(ActionId::ToggleTree),
                1 => self.execute_action(ActionId::ToggleHidden),
                2 => self.execute_action(ActionId::ToggleSize),
                3 => self.execute_action(ActionId::ToggleTime),
                _ => self.execute_action(ActionId::SortMenu),
            },
            _ => match item_idx {
                0 => self.execute_action(ActionId::GoParent),
                1 => self.execute_action(ActionId::FocusPath),
                2 => self.execute_action(ActionId::History),
                3 => self.execute_action(ActionId::HistoryJumpList),
                4 => self.execute_action(ActionId::JumpAdd),
                5 => self.execute_action(ActionId::FuzzyFindFile),
                6 => self.execute_action(ActionId::FuzzyLiveGrep),
                7 => self.execute_action(ActionId::FuzzyJumpDir),
                _ => self.execute_action(ActionId::ConnectionManager),
            },
        }
    }

    pub(super) fn commit_input_prompt(&mut self, kind: InputPromptKind, value: &str) {
        let trimmed = value.trim();
        match kind {
            InputPromptKind::PathBar => {
                if !trimmed.is_empty() {
                    if self.is_remote() && trimmed.starts_with('/') {
                        if let Some(session) = &self.remote_session {
                            let pid = session.profile.id.clone();
                            self.navigate_to_remote(&pid, trimmed);
                            return;
                        }
                    }
                    self.navigate_to(PathBuf::from(trimmed));
                }
            }
            InputPromptKind::Search => {
                self.search_query = value.to_string();
                self.apply_filter();
            }
            InputPromptKind::Rename { target } => {
                if !trimmed.is_empty() {
                    let was_current_dir =
                        normalize_tree_key(&self.current_dir) == normalize_tree_key(&target);
                    match rename::rename_entry(&target, trimmed) {
                        Ok(new_path) => {
                            if was_current_dir {
                                self.current_dir = new_path;
                                self.expand_ancestors_of_current_dir();
                            }
                            self.reload_dir();
                            self.status_message = format!("Renamed to: {trimmed}");
                        }
                        Err(e) => {
                            self.status_message = format!("Rename failed: {e:?}");
                        }
                    }
                }
            }
            InputPromptKind::RenameRemote { target } => {
                if !trimmed.is_empty() {
                    if let Some(session) = &self.remote_session {
                        let parent = rpath::parent(&target).unwrap_or_else(|| "/".to_string());
                        let new_path = rpath::join(&parent, trimmed);
                        match session.rename(&target, &new_path) {
                            Ok(()) => {
                                if self.remote_dir.as_deref() == Some(&target) {
                                    self.remote_dir = Some(new_path);
                                }
                                self.reload_dir();
                                self.status_message = format!("Renamed remote to: {trimmed}");
                            }
                            Err(e) => {
                                self.status_message = format!("Rename failed: {e}");
                            }
                        }
                    }
                }
            }
            InputPromptKind::NewFile => {
                if !trimmed.is_empty() {
                    match self.target_destination() {
                        TargetDestination::Local(dest_dir) => {
                            match create::create_entry(&dest_dir, trimmed, "file") {
                                Ok(()) => {
                                    self.reload_dir();
                                    self.status_message = format!("Created file: {trimmed}");
                                }
                                Err(e) => {
                                    self.status_message = format!("Failed to create file: {e:?}");
                                }
                            }
                        }
                        TargetDestination::Remote { profile_id, path } => {
                            if let Some(session) = self
                                .remote_session
                                .as_ref()
                                .filter(|s| s.profile.id == profile_id)
                            {
                                let rtarget = rpath::join(&path, trimmed);
                                match session.create_file(&rtarget) {
                                    Ok(()) => {
                                        self.reload_dir();
                                        self.status_message =
                                            format!("Created remote file: {trimmed}");
                                    }
                                    Err(e) => {
                                        self.status_message =
                                            format!("Failed to create remote file: {e}");
                                    }
                                }
                            }
                        }
                    }
                }
            }
            InputPromptKind::NewFolder => {
                if !trimmed.is_empty() {
                    match self.target_destination() {
                        TargetDestination::Local(dest_dir) => {
                            match create::create_entry(&dest_dir, trimmed, "folder") {
                                Ok(()) => {
                                    self.expanded_dirs.insert(normalize_tree_key(&dest_dir));
                                    self.reload_dir();
                                    self.status_message = format!("Created folder: {trimmed}");
                                }
                                Err(e) => {
                                    self.status_message = format!("Failed to create folder: {e:?}");
                                }
                            }
                        }
                        TargetDestination::Remote { profile_id, path } => {
                            if let Some(session) = self
                                .remote_session
                                .as_ref()
                                .filter(|s| s.profile.id == profile_id)
                            {
                                let rtarget = rpath::join(&path, trimmed);
                                match session.create_dir(&rtarget) {
                                    Ok(()) => {
                                        self.reload_dir();
                                        self.status_message =
                                            format!("Created remote folder: {trimmed}");
                                    }
                                    Err(e) => {
                                        self.status_message =
                                            format!("Failed to create remote folder: {e}");
                                    }
                                }
                            }
                        }
                    }
                }
            }
            InputPromptKind::ZipCreate => self.start_zip_create(trimmed.to_string()),
            InputPromptKind::ZipExtract { zip_path } => {
                self.start_zip_extract(zip_path, trimmed.to_string());
            }
        }
    }

    pub(super) fn execute_action_menu_item(&mut self, cursor: usize) {
        match cursor {
            0 => self.execute_action(ActionId::Open),
            1 => self.execute_action(ActionId::OpenDefault),
            2 => self.execute_action(ActionId::RunScript),
            3 => self.execute_action(ActionId::Copy),
            4 => self.execute_action(ActionId::Cut),
            5 => self.execute_action(ActionId::Paste),
            6 => self.execute_action(ActionId::Rename),
            7 => self.execute_action(ActionId::Delete),
            8 => self.execute_action(ActionId::NewFile),
            9 => self.execute_action(ActionId::NewFolder),
            10 => self.execute_action(ActionId::ZipCreate),
            11 => self.execute_action(ActionId::ZipExtract),
            12 => self.execute_action(ActionId::Properties),
            ext_idx => self.trigger_external_app(ext_idx - ACTION_MENU_FIXED_COUNT),
        }
    }
}
