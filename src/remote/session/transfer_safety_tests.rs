//! Actual SFTP packets over an in-process duplex stream; no host or credentials.
use super::transfers::Transfers;
use super::*;
use russh_sftp::protocol::{Attrs, Data, File, Handle as FileHandle, Name, Status, StatusCode};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Default)]
struct State {
    files: BTreeMap<String, Vec<u8>>,
    directories: BTreeSet<String>,
    listed: BTreeSet<String>,
    fail_remove: bool,
    fail_read: bool,
    fail_write: bool,
    fail_close: bool,
    fail_commit_once: bool,
    short_read: bool,
}
struct Server(Arc<Mutex<State>>);
fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}
impl Server {
    fn attrs(&self, id: u32, name: &str) -> Result<Attrs, StatusCode> {
        let state = self.0.lock().unwrap();
        if name == "/" || state.directories.contains(name) {
            return Ok(Attrs {
                id,
                attrs: FileAttributes {
                    permissions: Some(0o040755),
                    ..FileAttributes::empty()
                },
            });
        }
        let data = state.files.get(name).ok_or(StatusCode::NoSuchFile)?;
        Ok(Attrs {
            id,
            attrs: FileAttributes {
                size: Some(data.len() as u64),
                permissions: Some(0o100644),
                mtime: Some(1),
                ..FileAttributes::empty()
            },
        })
    }
}
impl russh_sftp::server::Handler for Server {
    type Error = StatusCode;
    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }
    async fn init(
        &mut self,
        _: u32,
        _: HashMap<String, String>,
    ) -> Result<russh_sftp::protocol::Version, Self::Error> {
        Ok(russh_sftp::protocol::Version::new())
    }
    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.attrs(id, &path)
    }
    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.attrs(id, &path)
    }
    async fn fstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.attrs(id, &path)
    }
    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        Ok(Name {
            id,
            files: vec![File::dummy(rpath::normalize(&path))],
        })
    }
    async fn open(
        &mut self,
        id: u32,
        path: String,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<FileHandle, Self::Error> {
        let mut state = self.0.lock().unwrap();
        if flags.contains(OpenFlags::CREATE) {
            if flags.contains(OpenFlags::EXCLUDE) && state.files.contains_key(&path) {
                return Err(StatusCode::Failure);
            }
            state.files.entry(path.clone()).or_default();
        }
        if !state.files.contains_key(&path) {
            return Err(StatusCode::NoSuchFile);
        }
        if flags.contains(OpenFlags::TRUNCATE) {
            state.files.insert(path.clone(), Vec::new());
        }
        Ok(FileHandle { id, handle: path })
    }
    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let state = self.0.lock().unwrap();
        if state.fail_read {
            return Err(StatusCode::Failure);
        }
        let data = state.files.get(&handle).ok_or(StatusCode::NoSuchFile)?;
        if offset as usize >= data.len() || state.short_read {
            return Err(StatusCode::Eof);
        }
        Ok(Data {
            id,
            data: data[offset as usize..(offset as usize + len as usize).min(data.len())].to_vec(),
        })
    }
    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        let mut state = self.0.lock().unwrap();
        if state.fail_write {
            return Err(StatusCode::Failure);
        }
        let file = state.files.get_mut(&handle).ok_or(StatusCode::NoSuchFile)?;
        file.resize(file.len().max(offset as usize + data.len()), 0);
        file[offset as usize..offset as usize + data.len()].copy_from_slice(&data);
        Ok(ok(id))
    }
    async fn close(&mut self, id: u32, _: String) -> Result<Status, Self::Error> {
        if self.0.lock().unwrap().fail_close {
            Err(StatusCode::Failure)
        } else {
            Ok(ok(id))
        }
    }
    async fn setstat(
        &mut self,
        id: u32,
        _: String,
        _: FileAttributes,
    ) -> Result<Status, Self::Error> {
        Ok(ok(id))
    }
    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.0.lock().unwrap().directories.insert(path);
        Ok(ok(id))
    }
    async fn opendir(&mut self, id: u32, path: String) -> Result<FileHandle, Self::Error> {
        self.0.lock().unwrap().listed.remove(&path);
        Ok(FileHandle { id, handle: path })
    }
    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, Self::Error> {
        let paths = {
            let mut state = self.0.lock().unwrap();
            if !state.listed.insert(handle.clone()) {
                return Err(StatusCode::Eof);
            }
            state
                .files
                .keys()
                .chain(state.directories.iter())
                .filter(|p| rpath::parent(p).as_ref() == Some(&handle))
                .cloned()
                .collect::<Vec<_>>()
        };
        let files = paths
            .iter()
            .map(|p| File::new(rpath::file_name(p), self.attrs(id, p).unwrap().attrs))
            .collect();
        Ok(Name { id, files })
    }
    async fn remove(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        if self.0.lock().unwrap().fail_remove {
            return Err(StatusCode::PermissionDenied);
        }
        self.0
            .lock()
            .unwrap()
            .files
            .remove(&path)
            .ok_or(StatusCode::NoSuchFile)?;
        Ok(ok(id))
    }
    async fn rename(&mut self, id: u32, from: String, to: String) -> Result<Status, Self::Error> {
        let mut state = self.0.lock().unwrap();
        if state.fail_commit_once && from.contains(".tuif-") && to == "/target" {
            state.fail_commit_once = false;
            return Err(StatusCode::Failure);
        }
        if state.files.contains_key(&to) {
            return Err(StatusCode::Failure);
        }
        let data = state.files.remove(&from).ok_or(StatusCode::NoSuchFile)?;
        state.files.insert(to, data);
        Ok(ok(id))
    }
}
fn fixture() -> (SftpSession, Arc<Mutex<State>>) {
    let state = Arc::new(Mutex::new(State::default()));
    let server = Server(state.clone());
    let session = runtime().block_on(async {
        let (client, stream) = tokio::io::duplex(256 * 1024);
        tokio::spawn(async move {
            russh_sftp::server::run(stream, server).await;
        });
        SftpSession::new(client).await.unwrap()
    });
    (session, state)
}
fn local() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("file.txt");
    std::fs::write(&path, b"NEW DATA").unwrap();
    (root, path)
}
#[test]
fn skipped_upload_and_download_are_not_completed_transfers() {
    let (sftp, state) = fixture();
    let (_root, path) = local();
    state
        .lock()
        .unwrap()
        .files
        .insert("/target".into(), b"ORIGINAL".to_vec());
    let transfer = Transfers { sftp: &sftp };
    let cancel = AtomicBool::new(false);
    let up = transfer
        .upload_with_progress(&path, "/target", &cancel, |_| {}, |_| ConflictChoice::Skip)
        .unwrap();
    let down = transfer
        .download_with_progress("/target", &path, &cancel, |_| {}, |_| ConflictChoice::Skip)
        .unwrap();
    for stats in [up, down] {
        assert_eq!((stats.files, stats.bytes, stats.skipped), (0, 0, 1));
    }
    assert_eq!(std::fs::read(path).unwrap(), b"NEW DATA");
    assert_eq!(state.lock().unwrap().files["/target"], b"ORIGINAL");
}
#[test]
fn failed_or_cancelled_download_keeps_the_existing_destination() {
    for fault in ["read", "short", "cancel", "close"] {
        let (sftp, state) = fixture();
        let (_root, path) = local();
        {
            let mut state = state.lock().unwrap();
            state
                .files
                .insert("/source".into(), b"REMOTE NEW DATA".to_vec());
            state.fail_read = fault == "read";
            state.short_read = fault == "short";
            state.fail_close = fault == "close";
        }
        let cancel = AtomicBool::new(false);
        let result = Transfers { sftp: &sftp }.download_with_progress(
            "/source",
            &path,
            &cancel,
            |_| {
                if fault == "cancel" {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            |_| ConflictChoice::Overwrite,
        );
        assert!(result.is_err(), "{fault}: {result:?}");
        assert_eq!(std::fs::read(&path).unwrap(), b"NEW DATA", "{fault}");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }
}
#[test]
fn failed_or_cancelled_upload_keeps_original_and_cleans_only_staging() {
    for fault in ["write", "close", "commit", "cancel"] {
        let (sftp, state) = fixture();
        let (_root, path) = local();
        {
            let mut state = state.lock().unwrap();
            state.files.insert("/target".into(), b"ORIGINAL".to_vec());
            state.fail_write = fault == "write";
            state.fail_close = fault == "close";
            state.fail_commit_once = fault == "commit";
        }
        let cancel = AtomicBool::new(false);
        let result = Transfers { sftp: &sftp }.upload_with_progress(
            &path,
            "/target",
            &cancel,
            |_| {
                if fault == "cancel" {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            |_| ConflictChoice::Overwrite,
        );
        assert!(result.is_err(), "{fault}: {result:?}");
        let state = state.lock().unwrap();
        assert_eq!(state.files["/target"], b"ORIGINAL", "{fault}");
        assert_eq!(state.files.len(), 1, "{fault}: {:?}", state.files.keys());
        assert_eq!(std::fs::read(&path).unwrap(), b"NEW DATA");
    }
}
#[test]
fn complete_staged_transfers_publish_the_new_data() {
    let (sftp, state) = fixture();
    let (_root, path) = local();
    state
        .lock()
        .unwrap()
        .files
        .insert("/target".into(), b"ORIGINAL".to_vec());
    let transfer = Transfers { sftp: &sftp };
    assert_eq!(transfer.upload(&path, "/target").unwrap().files, 1);
    assert_eq!(state.lock().unwrap().files["/target"], b"NEW DATA");
    std::fs::write(&path, b"LOCAL OLD").unwrap();
    assert_eq!(transfer.download("/target", &path).unwrap().files, 1);
    assert_eq!(std::fs::read(path).unwrap(), b"NEW DATA");
    assert_eq!(state.lock().unwrap().files.len(), 1);
}
#[test]
fn remote_move_honors_skip_cancel_and_same_path() {
    let (sftp, state) = fixture();
    {
        let mut state = state.lock().unwrap();
        state.files.insert("/source".into(), b"NEW".to_vec());
        state.files.insert("/target".into(), b"OLD".to_vec());
    }
    let transfer = Transfers { sftp: &sftp };
    let cancel = AtomicBool::new(false);
    assert_eq!(
        transfer
            .move_remote("/source", "/source", &cancel, |_| panic!())
            .unwrap()
            .skipped,
        1
    );
    assert_eq!(
        transfer
            .move_remote("/source", "/target", &cancel, |_| ConflictChoice::Skip)
            .unwrap()
            .skipped,
        1
    );
    assert!(transfer
        .move_remote("/source", "/target", &cancel, |_| ConflictChoice::Cancel)
        .is_err());
    assert!(cancel.load(Ordering::Relaxed));
    let state = state.lock().unwrap();
    assert_eq!(state.files["/source"], b"NEW");
    assert_eq!(state.files["/target"], b"OLD");
}

#[test]
fn targets_appearing_during_upload_or_download_are_not_overwritten() {
    let (sftp, state) = fixture();
    let (root, path) = local();
    state
        .lock()
        .unwrap()
        .files
        .insert("/source".into(), b"REMOTE".to_vec());
    let transfer = Transfers { sftp: &sftp };
    let cancel = AtomicBool::new(false);
    let target = root.path().join("new.txt");
    let result = transfer.download_with_progress(
        "/source",
        &target,
        &cancel,
        |_| {
            std::fs::write(&target, b"APPEARED").unwrap();
        },
        |_| panic!("initially absent"),
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"APPEARED");
    let result = transfer.upload_with_progress(
        &path,
        "/target",
        &cancel,
        |_| {
            state
                .lock()
                .unwrap()
                .files
                .insert("/target".into(), b"APPEARED".to_vec());
        },
        |_| panic!("initially absent"),
    );
    assert!(result.is_err());
    assert_eq!(state.lock().unwrap().files["/target"], b"APPEARED");
}
#[test]
fn a_changed_remote_source_is_not_deleted_after_copy() {
    let (sftp, state) = fixture();
    state
        .lock()
        .unwrap()
        .files
        .insert("/source".into(), b"OLD".to_vec());
    let transfer = Transfers { sftp: &sftp };
    let snapshot = transfer.snapshot_source("/source").unwrap();
    state
        .lock()
        .unwrap()
        .files
        .insert("/source".into(), b"NEW CONTENT".to_vec());
    assert!(transfer.remove_snapshot(snapshot).is_err());
    assert_eq!(state.lock().unwrap().files["/source"], b"NEW CONTENT");
}
#[test]
fn overwrite_remote_move_publishes_new_data_and_removes_only_the_source() {
    let (sftp, state) = fixture();
    {
        let mut state = state.lock().unwrap();
        state.files.insert("/source".into(), b"NEW".to_vec());
        state.files.insert("/target".into(), b"OLD".to_vec());
    }
    let stats = Transfers { sftp: &sftp }
        .move_remote("/source", "/target", &AtomicBool::new(false), |_| {
            ConflictChoice::Overwrite
        })
        .unwrap();
    assert_eq!(stats.files, 1);
    let state = state.lock().unwrap();
    assert_eq!(state.files["/target"], b"NEW");
    assert_eq!(state.files.len(), 1);
}

#[test]
fn a_folder_with_skipped_files_has_an_incomplete_receipt_in_both_directions() {
    let (sftp, state) = fixture();
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("a"), b"NEW A").unwrap();
    std::fs::write(source.join("b"), b"NEW B").unwrap();
    {
        let mut state = state.lock().unwrap();
        state.directories.insert("/folder".into());
        state.files.insert("/folder/a".into(), b"OLD A".to_vec());
    }
    let transfer = Transfers { sftp: &sftp };
    let cancel = AtomicBool::new(false);
    let upload = transfer
        .upload_with_progress(
            &source,
            "/folder",
            &cancel,
            |_| {},
            |_| ConflictChoice::Skip,
        )
        .unwrap();
    assert_eq!((upload.files, upload.skipped), (1, 1));
    assert_eq!(state.lock().unwrap().files["/folder/a"], b"OLD A");
    let dest = root.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    std::fs::write(dest.join("a"), b"LOCAL A").unwrap();
    let download = transfer
        .download_with_progress("/folder", &dest, &cancel, |_| {}, |_| ConflictChoice::Skip)
        .unwrap();
    assert_eq!((download.files, download.skipped), (1, 1));
    assert_eq!(std::fs::read(dest.join("a")).unwrap(), b"LOCAL A");
    assert_eq!(std::fs::read(dest.join("b")).unwrap(), b"NEW B");
}
#[test]
fn remote_source_removal_errors_are_returned() {
    let (sftp, state) = fixture();
    state
        .lock()
        .unwrap()
        .files
        .insert("/source".into(), b"DATA".to_vec());
    let transfer = Transfers { sftp: &sftp };
    let snapshot = transfer.snapshot_source("/source").unwrap();
    state.lock().unwrap().fail_remove = true;
    assert!(transfer.remove_snapshot(snapshot).is_err());
    assert!(state.lock().unwrap().files.contains_key("/source"));
}
