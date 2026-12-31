//! `fs/` (SPEC-0300-0009 §7, R-70/R-71): the single directory-enumeration
//! command used by both the file list and the tree (R-41 — the tree passes
//! `sort_key: "name"`, `sort_order: "asc"`, dir-only filtering happens on the
//! frontend/caller side of this same command, not via a second backend
//! command). A local reload can also share its unsorted snapshot with the tree.

use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// R-71: `type` (a Rust keyword) is represented as `entry_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryType {
    File,
    Dir,
}

/// R-71: the 7 fields returned by `fs_list_dir`, 1:1 with the frontend type.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub entry_type: EntryType,
    pub size: u64,
    pub modified: String,
    pub hidden: bool,
    pub ext: String,
}

fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.')
}

/// Extension without the leading dot (R-71). Directories never carry an
/// extension.
fn extract_ext(name: &str, is_dir: bool) -> String {
    if is_dir {
        return String::new();
    }
    match name.rfind('.') {
        // A dot at position 0 is a dotfile name, not an extension separator
        // (e.g. ".hidden.txt" still has an extension "txt", but a plain
        // ".gitignore"-style name with no further dot has none).
        Some(idx) if idx > 0 => name[idx + 1..].to_string(),
        _ => String::new(),
    }
}

/// Modified time as a zero-padded, lexicographically-sortable string
/// (R-71 notes the exact text format is TBD; this only needs to sort
/// consistently with "modified" as a string, per R-33).
fn format_modified(modified: std::time::SystemTime) -> String {
    let secs = modified
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:020}", secs)
}

/// R-70: the single directory-enumeration command
/// `fs_list_dir(path, show_hidden, sort_key, sort_order) -> Vec<Entry>`.
pub fn fs_list_dir(
    path: &Path,
    show_hidden: bool,
    sort_key: &str,
    sort_order: &str,
) -> io::Result<Vec<Entry>> {
    fs_list_dir_with_options(
        path,
        show_hidden,
        sort_key,
        sort_order,
        sort_key == "type",
        false,
    )
}

pub fn fs_list_dir_with_options(
    path: &Path,
    show_hidden: bool,
    sort_key: &str,
    sort_order: &str,
    dirs_first: bool,
    natural_sort: bool,
) -> io::Result<Vec<Entry>> {
    let mut entries = read_dir_entries(path, show_hidden)?;
    sort_entries_with_options(&mut entries, sort_key, sort_order, dirs_first, natural_sort);
    Ok(entries)
}

/// Shared unsorted snapshot. Keeping reading separate lets the local reload
/// derive tree children before sorting the file list, without a second scan.
pub(crate) fn read_dir_entries(path: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();

    for dir_entry in std::fs::read_dir(path)? {
        let dir_entry = dir_entry?;
        let name = dir_entry.file_name().to_string_lossy().into_owned();
        let hidden = is_hidden_name(&name);

        if hidden && !show_hidden {
            continue;
        }

        let metadata = dir_entry.metadata()?;
        let is_dir = metadata.is_dir();
        let entry_type = if is_dir {
            EntryType::Dir
        } else {
            EntryType::File
        };
        let size = if is_dir { 0 } else { metadata.len() };
        let modified = metadata.modified().map(format_modified).unwrap_or_default();
        let ext = extract_ext(&name, is_dir);

        entries.push(Entry {
            name,
            path: dir_entry.path(),
            entry_type,
            size,
            modified,
            ext,
            hidden,
        });
    }

    Ok(entries)
}

pub fn sort_entries(entries: &mut [Entry], sort_key: &str, sort_order: &str) {
    sort_entries_with_options(entries, sort_key, sort_order, sort_key == "type", false);
}

pub fn sort_entries_with_options(
    entries: &mut [Entry],
    sort_key: &str,
    sort_order: &str,
    dirs_first: bool,
    natural_sort: bool,
) {
    // Case folding allocates, so compute each key once rather than once per
    // comparison. Keep the directory group ascending even for descending sort.
    if !natural_sort && !matches!(sort_key, "size" | "modified") {
        let group = |e: &Entry| dirs_first && e.entry_type != EntryType::Dir;
        let key = |e: &Entry| {
            let ext = if sort_key == "type" {
                e.ext.to_lowercase()
            } else {
                String::new()
            };
            (ext, e.name.to_lowercase())
        };
        if sort_order == "desc" {
            entries.sort_by_cached_key(|e| (group(e), std::cmp::Reverse(key(e))));
        } else {
            entries.sort_by_cached_key(|e| (group(e), key(e)));
        }
        return;
    }
    entries.sort_by(|a, b| {
        if dirs_first {
            let a_is_dir = a.entry_type == EntryType::Dir;
            let b_is_dir = b.entry_type == EntryType::Dir;
            match (a_is_dir, b_is_dir) {
                (true, false) => return Ordering::Less,
                (false, true) => return Ordering::Greater,
                _ => {}
            }
        }

        let ordering = match sort_key {
            // R-33: case-insensitive name comparison.
            "size" => a.size.cmp(&b.size),
            // R-33: dirs first, then (lowercased) extension, then (lowercased) name.
            "type" => {
                compare_natural(&a.ext, &b.ext).then_with(|| compare_natural(&a.name, &b.name))
            }
            // R-33: modified compared as a string.
            "modified" => a.modified.cmp(&b.modified),
            // "name" (and any unrecognized key defaults to name, per R-30).
            _ => compare_natural(&a.name, &b.name),
        };

        if sort_order == "desc" {
            ordering.reverse()
        } else {
            ordering
        }
    });
}

/// Natural (alphanumeric) sorting comparison.
/// E.g. "file2.txt" comes before "file10.txt".
pub fn compare_natural(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    while let (Some(&ca), Some(&cb)) = (a_chars.peek(), b_chars.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut na: u64 = 0;
            let mut num_digits_a = 0;
            while let Some(&c) = a_chars.peek() {
                if let Some(d) = c.to_digit(10) {
                    na = na.saturating_mul(10).saturating_add(d as u64);
                    num_digits_a += 1;
                    a_chars.next();
                } else {
                    break;
                }
            }

            let mut nb: u64 = 0;
            let mut num_digits_b = 0;
            while let Some(&c) = b_chars.peek() {
                if let Some(d) = c.to_digit(10) {
                    nb = nb.saturating_mul(10).saturating_add(d as u64);
                    num_digits_b += 1;
                    b_chars.next();
                } else {
                    break;
                }
            }

            if na != nb {
                return na.cmp(&nb);
            }
            if num_digits_a != num_digits_b {
                return num_digits_a.cmp(&num_digits_b);
            }
        } else {
            // Iterator comparison preserves Unicode lowercase expansions
            // (e.g. İ -> i + combining dot) without allocating two Vecs.
            let ordering = ca.to_lowercase().cmp(cb.to_lowercase());
            if ordering != Ordering::Equal {
                return ordering;
            }
            a_chars.next();
            b_chars.next();
        }
    }

    match (a_chars.peek(), b_chars.peek()) {
        (None, None) => a.cmp(b),
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(_), Some(_)) => unreachable!(),
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
