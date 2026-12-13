//! Actual external boundaries of the shared business core.
use reqwest::StatusCode;
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub(crate) enum Route<'a> {
    User,
    Books,
    Search { query: &'a str, page: u64 },
    Toc(u64),
    Docs(u64),
    Doc { book: u64, doc: u64 },
    Markdown { book: u64, doc: u64 },
    Edit { book: u64, doc: u64 },
}

pub(crate) type Reply = io::Result<(StatusCode, Option<Value>)>;

pub(crate) trait Transport: Send + Sync {
    fn get(&self, cookie: &str, route: Route<'_>) -> Reply;
    fn create_doc(&self, cookie: &str, payload: &Value) -> Reply;
    fn save_lake(&self, cookie: &str, doc: u64, payload: &Value) -> Reply;
    fn publish(&self, cookie: &str, doc: u64) -> Reply;
}

pub(crate) trait Credentials: Send + Sync {
    fn read(&self) -> io::Result<Option<String>>;
    fn store(&self, cookie: &str) -> io::Result<()>;
    fn remove(&self) -> io::Result<()>;
    fn doctor(&self) -> io::Result<()>;
}

// The returned guard releases the exclusive lock when dropped.
pub(crate) trait LockGuard: Send {}

pub(crate) trait Storage: Send + Sync {
    fn load(&self, path: &Path) -> io::Result<String>;
    fn exists(&self, path: &Path) -> io::Result<bool>;
    fn persist(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn state_dir(&self) -> io::Result<PathBuf>;
    fn lock(&self, dir: &Path, book: u64, doc: u64) -> io::Result<Box<dyn LockGuard>>;
    fn read_backup(&self, path: &Path) -> io::Result<Value>;
    fn new_backup_id(&self, book: u64, doc: u64) -> io::Result<String>;
}

/// Shared service context, assembled at the entry boundary.
#[derive(Clone, Copy)]
pub struct Core<'a> {
    pub(crate) transport: &'a dyn Transport,
    pub(crate) credentials: &'a dyn Credentials,
    pub(crate) storage: &'a dyn Storage,
}

impl Core<'_> {
    pub(crate) fn stored_cookie(&self) -> io::Result<String> {
        self.credentials.read()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Not authenticated; run yuque auth login",
            )
        })
    }
}
