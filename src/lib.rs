//! `tuif` library root (SPEC-0200-0001, SPEC-0300-0001).

#![deny(unsafe_code)]

pub mod app;
pub mod archive;
pub mod config;
pub mod external_apps;
pub mod fs;
pub mod fs_ops;
pub mod keymap;
pub mod pane_ipc;
pub mod remote;
pub mod shared;
pub mod theme;
pub mod tui;
pub mod viewer;
