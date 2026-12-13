//! Concrete implementations of the core's three external ports.
pub(crate) mod credentials;
pub(crate) mod files;
pub(crate) mod http;

use crate::core::{
    Core,
    ports::{Credentials, LockGuard, Reply, Route, Storage, Transport},
};
use serde_json::Value;
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

struct System;

impl Transport for System {
    fn get(&self, cookie: &str, route: Route<'_>) -> Reply {
        http::get(cookie, route)
    }

    fn create_doc(&self, cookie: &str, payload: &Value) -> Reply {
        http::create_doc(cookie, payload)
    }

    fn save_lake(&self, cookie: &str, doc: u64, payload: &Value) -> Reply {
        http::save_lake(cookie, doc, payload)
    }

    fn publish(&self, cookie: &str, doc: u64) -> Reply {
        http::publish(cookie, doc)
    }
}

impl Credentials for System {
    fn read(&self) -> io::Result<Option<String>> {
        credentials::read()
    }

    fn store(&self, cookie: &str) -> io::Result<()> {
        credentials::store(cookie)
    }

    fn remove(&self) -> io::Result<()> {
        credentials::remove()
    }

    fn doctor(&self) -> io::Result<()> {
        credentials::doctor()
    }
}

impl LockGuard for File {}

impl Storage for System {
    fn load(&self, path: &Path) -> io::Result<String> {
        files::load(path)
    }

    fn exists(&self, path: &Path) -> io::Result<bool> {
        path.try_exists()
    }

    fn persist(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        files::persist(path, bytes)
    }

    fn state_dir(&self) -> io::Result<PathBuf> {
        files::state_dir()
    }

    fn lock(&self, dir: &Path, book: u64, doc: u64) -> io::Result<Box<dyn LockGuard>> {
        Ok(Box::new(files::document_lock(dir, book, doc)?))
    }

    fn read_backup(&self, path: &Path) -> io::Result<Value> {
        files::read_backup(path)
    }

    fn new_backup_id(&self, book: u64, doc: u64) -> io::Result<String> {
        files::new_backup_id(book, doc)
    }
}

pub(crate) fn service() -> Core<'static> {
    static SYSTEM: System = System;
    Core {
        transport: &SYSTEM,
        credentials: &SYSTEM,
        storage: &SYSTEM,
    }
}
