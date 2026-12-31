//! `fs_ops/` — copy / move / delete / rename / create logic for `tuif`.

pub mod create;
pub mod delete;
pub mod error;
pub mod external_transfer;
pub mod fast_copy;
pub mod guarded;
pub mod name_validation;
pub mod os_clipboard;
pub mod preflight;
pub mod rename;
pub(crate) mod safe_file;
pub(crate) mod source_snapshot;
pub mod transfer;
#[cfg(windows)]
mod windows_trash;

#[cfg(test)]
mod data_safety_tests;
#[cfg(test)]
mod detect_conflicts_tests;
#[cfg(test)]
mod guarded_tests;
#[cfg(test)]
mod os_clipboard_tests;
#[cfg(test)]
mod overwrite_merge_tests;
#[cfg(test)]
mod test_support;
