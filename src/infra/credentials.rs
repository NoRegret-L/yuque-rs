//! OS credential storage; never exposes credentials through adapter results.
use std::io;

fn credential() -> io::Result<keyring::Entry> {
    keyring::Entry::new("yuque-rs", "session")
        .map_err(|_| io::Error::other("Credential store unavailable"))
}

pub(crate) fn stored_cookie() -> io::Result<String> {
    match credential()?.get_password() {
        Ok(cookie) => Ok(cookie),
        Err(keyring::Error::NoEntry) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Not authenticated; run yuque auth login",
        )),
        Err(_) => Err(io::Error::other("Could not read credential")),
    }
}

pub(crate) fn read() -> io::Result<Option<String>> {
    match credential()?.get_password() {
        Ok(cookie) => Ok(Some(cookie)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(io::Error::other("Could not read credential")),
    }
}

pub(crate) fn store(cookie: &str) -> io::Result<()> {
    credential()?
        .set_password(cookie)
        .map_err(|_| io::Error::other("Could not store credential"))
}

pub(crate) fn remove() -> io::Result<()> {
    match credential()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(io::Error::other("Could not delete credential")),
    }
}

pub(crate) fn doctor() -> io::Result<()> {
    read()
        .map(|_| ())
        .map_err(|_| io::Error::other("Credential store unavailable"))
}
