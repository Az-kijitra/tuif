//! Stage complete file contents beside the destination before publishing them.
use std::{fs, io, path::Path};
use tempfile::NamedTempFile;

pub(crate) fn stage(target: &Path) -> io::Result<NamedTempFile> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("destination has no parent"))?;
    NamedTempFile::new_in(parent)
}

pub(crate) fn commit(temp: NamedTempFile, target: &Path, overwrite: bool) -> io::Result<()> {
    temp.as_file().sync_all()?;
    if overwrite {
        temp.persist(target).map_err(|e| e.error)?;
    } else {
        temp.persist_noclobber(target).map_err(|e| e.error)?;
    }
    Ok(())
}

pub(crate) fn copy(source: &Path, target: &Path, overwrite: bool) -> io::Result<()> {
    let temp = stage(target)?;
    fs::copy(source, temp.path())?;
    commit(temp, target, overwrite)
}
