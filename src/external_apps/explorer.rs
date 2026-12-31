//! Explorer folder targets and its non-CRT command-line quoting.

use std::path::{Path, PathBuf};

use super::LaunchTarget;

pub(super) fn is_explorer_program(path: &Path) -> bool {
    path.file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer"))
}

fn shell_path(path: &str) -> String {
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}

pub fn explorer_directory_target(directory: &Path) -> Result<LaunchTarget, String> {
    let absolute = if directory.is_absolute() {
        directory.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("Cannot resolve Explorer folder: {error}"))?
            .join(directory)
    };
    let text = absolute
        .to_str()
        .ok_or_else(|| "Explorer folder is not valid Unicode".to_string())?;
    #[cfg(windows)]
    let text = text.replace('/', "\\");
    let folder = PathBuf::from(shell_path(&text));
    #[cfg(windows)]
    if !crate::shared::abs_path::is_absolute_path_buf(&folder) {
        return Err("Explorer requires an absolute local folder or UNC path".to_string());
    }
    if !folder.is_dir() {
        return Err(format!(
            "Explorer folder does not exist or is not accessible: {}",
            folder.display()
        ));
    }
    Ok(LaunchTarget::from_current_dir(&folder))
}

#[cfg(windows)]
pub(super) fn quote_folder_argument(folder: &str) -> Result<String, String> {
    if folder.contains(['"', '\0']) {
        return Err("Invalid character in Explorer folder path".to_string());
    }
    Ok(format!("\"{folder}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_paths_remove_verbatim_prefixes_and_keep_unc_roots() {
        assert_eq!(shell_path(r"\\?\C:\日本語 folder"), r"C:\日本語 folder");
        assert_eq!(
            shell_path(r"\\?\UNC\server\share\日本語 folder"),
            r"\\server\share\日本語 folder"
        );
        assert_eq!(shell_path(r"C:\"), r"C:\");
    }

    #[cfg(windows)]
    #[test]
    fn folder_quoting_protects_commas_spaces_and_preserves_trailing_backslashes() {
        for (path, expected) in [
            (r"C:\", r#""C:\""#),
            (
                r"D:\日本語 folder,with comma\",
                r#""D:\日本語 folder,with comma\""#,
            ),
            (r"\\server\share\", r#""\\server\share\""#),
        ] {
            assert_eq!(quote_folder_argument(path).unwrap(), expected);
        }
        assert!(quote_folder_argument("C:\\bad\"name").is_err());
        assert!(quote_folder_argument("C:\\bad\0name").is_err());
    }

    #[test]
    fn directory_targets_are_absolute_and_missing_folders_are_errors() {
        let root = tempfile::tempdir().unwrap();
        let canonical = root.path().canonicalize().unwrap();
        let target = explorer_directory_target(&canonical).unwrap();
        assert!(target.dir.is_absolute());
        assert!(!target.dir.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(target.path, target.dir);
        assert!(explorer_directory_target(&root.path().join("missing")).is_err());
        let relative = explorer_directory_target(Path::new(".")).unwrap();
        assert_eq!(
            relative.dir.canonicalize().unwrap(),
            std::env::current_dir().unwrap().canonicalize().unwrap()
        );
    }
}
