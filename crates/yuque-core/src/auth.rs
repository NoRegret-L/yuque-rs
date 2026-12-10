use chromiumoxide::{Browser, BrowserConfig, Page};
use directories::ProjectDirs;
use futures::StreamExt;
use std::{fs, io, path::PathBuf, time::Duration};

mod profile;
use profile::ProfileLock;

const HOME: &str = "https://www.yuque.com/";
const PROBE: &str = include_str!("probe.js");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Session {
    Authenticated,
    Unauthenticated,
    Indeterminate,
}

impl Session {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Authenticated => "authenticated",
            Self::Unauthenticated => "unauthenticated",
            Self::Indeterminate => "indeterminate",
        }
    }
}

fn classify(code: u8) -> Session {
    match code {
        1 => Session::Authenticated,
        2 => Session::Unauthenticated,
        _ => Session::Indeterminate,
    }
}

pub fn profile_path() -> io::Result<PathBuf> {
    ProjectDirs::from("com", "NoRegret-L", "yuque-rs")
        .map(|p| p.data_local_dir().join("browser-profile"))
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("No absolute user data directory"))
}

fn ensure_profile(path: &std::path::Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(io::Error::other("Profile must be a real directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other("Profile directory must have mode 0700"));
        }
    }
    Ok(())
}

async fn probe(page: &Page) -> Session {
    match page.evaluate_function(PROBE).await {
        Ok(result) => classify(result.into_value::<u8>().unwrap_or(0)),
        Err(_) => Session::Indeterminate,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Login,
    Status,
    Logout,
}

pub async fn check(action: Action) -> io::Result<Session> {
    let path = profile_path()?;
    if action != Action::Login && !path.try_exists()? {
        return Ok(Session::Unauthenticated);
    }
    ensure_profile(&path)?;
    let _lock = ProfileLock::acquire(&path)?;
    let mut config = BrowserConfig::builder()
        .user_data_dir(&path)
        .disable_default_args()
        .arg("--no-first-run")
        .arg("--disable-sync")
        .port(0)
        .arg("--remote-debugging-address=127.0.0.1")
        .respect_https_errors();
    if action != Action::Status {
        config = config.with_head();
    }
    let config = config
        .build()
        .map_err(|_| io::Error::other("Browser configuration failed"))?;
    let (mut browser, mut handler) = Browser::launch(config).await.map_err(|_| {
        io::Error::other("Could not launch Chrome/Chromium; close other yuque sessions")
    })?;
    let task = tokio::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });
    let result = async {
        if action != Action::Status {
            let page = browser
                .new_page(HOME)
                .await
                .map_err(|_| io::Error::other("Could not open Yuque"))?;
            page.bring_to_front()
                .await
                .map_err(|_| io::Error::other("Could not activate browser"))?;
            if action == Action::Login {
                eprintln!("Sign in to Yuque in the browser, then press Enter here to verify.");
            } else {
                eprintln!("Sign out using Yuque's website, then press Enter here to verify.");
            }
            let mut line = String::new();
            if io::stdin().read_line(&mut line)? == 0 {
                return Err(io::Error::other("Operation cancelled"));
            }
        }
        let page = browser
            .new_page(HOME)
            .await
            .map_err(|_| io::Error::other("Could not open verification page"))?;
        Ok(probe(&page).await)
    }
    .await;
    // Browser close flushes its own profile. Never export cookies or page data.
    let closed = tokio::time::timeout(Duration::from_secs(15), async {
        browser
            .close()
            .await
            .map_err(|_| io::Error::other("Browser close failed"))?;
        browser
            .wait()
            .await
            .map_err(|_| io::Error::other("Browser wait failed"))?;
        Ok::<(), io::Error>(())
    })
    .await;
    if !matches!(closed, Ok(Ok(()))) {
        let _ = tokio::time::timeout(Duration::from_secs(15), async {
            let _ = browser.kill().await;
            let _ = browser.wait().await;
        })
        .await;
        task.abort();
        return Err(io::Error::other("Browser did not close cleanly"));
    }
    task.abort();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_probe_outcomes_fail_closed() {
        for (code, expected) in [
            (1, Session::Authenticated),
            (2, Session::Unauthenticated),
            (0, Session::Indeterminate),
            (3, Session::Indeterminate),
            (255, Session::Indeterminate),
        ] {
            assert_eq!(classify(code), expected);
        }
    }
}
