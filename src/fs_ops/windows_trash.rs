//! Recycle the selected item itself, without queuing its children separately.
//!
//! trash 3.3 traverses directories first on Windows. When a directory is locked,
//! that can empty it before failing to remove the directory, and its COM wrapper
//! does not check GetAnyOperationsAborted. Keep this platform detail here.

#![allow(unsafe_code)] // Windows COM calls are confined to this module.

use std::{fs, io, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    core::PCWSTR,
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
            FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO,
            FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
        },
    },
};

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: created only after a successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
    if !crate::shared::abs_path::is_absolute_path_buf(path) {
        return Err("source path must be absolute".into());
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    if wide[..wide.len().saturating_sub(1)].contains(&0) {
        return Err("source path contains a NUL character".into());
    }
    // SAFETY: COM is initialized on this worker thread, all interfaces are local
    // and dropped before the apartment guard, and wide stays alive for parsing.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let _apartment = ComApartment;
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
        operation
            .SetOperationFlags(
                (FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_NOCONFIRMMKDIR)
                    | FOF_ALLOWUNDO
                    | FOF_WANTNUKEWARNING
                    | FOFX_ADDUNDORECORD
                    | FOFX_RECYCLEONDELETE
                    | FOFX_EARLYFAILURE,
            )
            .map_err(|e| e.to_string())?;
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(|e| e.to_string())?;
        operation
            .DeleteItem(&item, None)
            .map_err(|e| e.to_string())?;
        let result = operation.PerformOperations();
        // A successful HRESULT alone does not mean that the item was recycled.
        let aborted = operation
            .GetAnyOperationsAborted()
            .map_err(|e| e.to_string())?;
        result.map_err(|e| e.to_string())?;
        if aborted.as_bool() {
            return Err("Recycle Bin operation was stopped; the item may be in use".into());
        }
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
        Ok(_) => Err("item remains at its original path; it may be in use".into()),
    }
}
