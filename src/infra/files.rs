//! Bounded local input and exclusive, verified snapshot storage.
use crate::core::input::load_reader;
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub(crate) fn load(path: &Path) -> io::Result<String> {
    if !path.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(invalid("Expected a regular input file"));
    }
    let file = File::open(path).map_err(|_| invalid("Cannot open input file"))?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Expected a regular input file"));
    }
    load_reader(file)
}

pub(crate) fn persist(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > MAX_BACKUP_BYTES {
        return Err(invalid("Backup exceeds size limit"));
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    file.rewind()?;
    let mut check = Vec::new();
    file.take(bytes.len() as u64 + 1).read_to_end(&mut check)?;
    if check != bytes {
        return Err(io::Error::other("Backup readback mismatch"));
    }
    Ok(())
}

// Stable per-user storage; no AI-supplied filesystem paths.
pub(crate) fn state_dir() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA");
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME");
    let base = base
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_dir())
        .ok_or_else(|| invalid("Missing private user data directory"))?;
    let path = base.join(".yuque-rs");
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    match builder.create(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(invalid("Unsafe user data directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(invalid("User data directory is not private"));
        }
    }
    Ok(path)
}

pub(crate) fn document_lock(dir: &Path, book: u64, doc: u64) -> io::Result<File> {
    let path = dir.join(format!("document-{book}-{doc}.lock"));
    if fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_file()) {
        return Err(invalid("Unsafe document lock"));
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    file.try_lock()
        .map_err(|_| invalid("Document is locked by another local operation"))?;
    Ok(file)
}

const MAX_BACKUP_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn read_backup(path: &Path) -> io::Result<Value> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_BACKUP_BYTES {
        return Err(invalid(
            "Backup must be a regular file no larger than 64 MiB",
        ));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Backup must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BACKUP_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BACKUP_BYTES {
        return Err(invalid("Backup exceeds size limit"));
    }
    serde_json::from_slice(&bytes).map_err(|_| invalid("Invalid backup JSON"))
}

pub(crate) fn new_backup_id(book: u64, doc: u64) -> io::Result<String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    Ok(format!(
        "backup-{book}-{doc}-{stamp}-{}.json",
        std::process::id()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_never_replaces_file() {
        let path = std::env::temp_dir().join(format!("yuque-backup-test-{}", std::process::id()));
        persist(&path, b"first").unwrap();
        assert!(persist(&path, b"second").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn document_lock_is_exclusive_across_processes() {
        use std::{
            process::Command,
            thread,
            time::{Duration, Instant},
        };
        let dir = std::env::temp_dir().join(format!("yuque-lock-{}-{}", std::process::id(), 7));
        fs::create_dir_all(&dir).unwrap();
        let ready = dir.join("ready");
        let release = dir.join("release");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "infra::files::tests::lock_child_process_holds_document_lock",
                "--nocapture",
            ])
            .env("YUQUE_LOCK_TEST_DIR", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.exists() && Instant::now() < deadline && child.try_wait().unwrap().is_none() {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            ready.exists(),
            "child process did not acquire document lock"
        );
        assert!(document_lock(&dir, 2, 7).is_err());
        fs::write(&release, b"release").unwrap();
        assert!(child.wait().unwrap().success());
        assert!(document_lock(&dir, 2, 7).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lock_child_process_holds_document_lock() {
        let Ok(dir) = std::env::var("YUQUE_LOCK_TEST_DIR") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let _lock = document_lock(&dir, 2, 7).unwrap();
        fs::write(dir.join("ready"), b"ready").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !dir.join("release").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            dir.join("release").exists(),
            "parent did not release lock test"
        );
    }
}
