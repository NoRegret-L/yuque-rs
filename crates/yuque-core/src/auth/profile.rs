use std::{
    fs::{File, OpenOptions, TryLockError},
    io,
    path::Path,
};

pub(super) struct ProfileLock {
    _file: File,
}

impl ProfileLock {
    pub(super) fn acquire(profile: &Path) -> io::Result<Self> {
        let path = profile.join(".yuque-rs.lock");
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // The profile directory is private. Do not remove or replace the lock file:
        // all cooperating processes must lock the same inode.
        let file = options.open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Dedicated browser profile is already in use",
            )),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};

    #[test]
    fn exclusive_lock_is_released_on_drop() {
        let unique = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "yuque-lock-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        let first = ProfileLock::acquire(&path).unwrap();
        let second = ProfileLock::acquire(&path);
        assert!(matches!(
            second,
            Err(ref error) if error.kind() == io::ErrorKind::WouldBlock
        ));
        drop(first);
        let third = ProfileLock::acquire(&path).unwrap();
        drop(third);
        fs::remove_dir_all(path).unwrap();
    }
}
