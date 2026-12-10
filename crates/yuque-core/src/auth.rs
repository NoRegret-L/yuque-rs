use reqwest::{
    StatusCode,
    blocking::Client,
    header::{ACCEPT, CACHE_CONTROL, COOKIE, HeaderValue},
    redirect::Policy,
};
use std::{io, time::Duration};

const ENDPOINT: &str = "https://www.yuque.com/api/mine";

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Login,
    Status,
    Logout,
}

fn credential() -> io::Result<keyring::Entry> {
    keyring::Entry::new("yuque-rs", "session")
        .map_err(|_| io::Error::other("Credential store unavailable"))
}

fn cookie_header(cookie: &str) -> io::Result<HeaderValue> {
    if cookie.trim().is_empty() || !cookie.contains('=') || cookie.contains(['\r', '\n']) {
        return Err(io::Error::other("Invalid Cookie header"));
    }
    let mut value =
        HeaderValue::from_str(cookie).map_err(|_| io::Error::other("Invalid Cookie header"))?;
    value.set_sensitive(true);
    Ok(value)
}

fn classify(status: StatusCode, body: Option<&serde_json::Value>) -> Session {
    if status == StatusCode::UNAUTHORIZED {
        return Session::Unauthenticated;
    }
    if !status.is_success() {
        return Session::Indeterminate;
    }
    if let Some(user) = body.and_then(|value| value.get("data")) {
        if user
            .get("id")
            .and_then(|id| id.as_u64())
            .is_some_and(|id| id > 0 && id <= 9_007_199_254_740_991)
            && user
                .get("login")
                .and_then(|login| login.as_str())
                .is_some_and(|login| !login.trim().is_empty())
        {
            return Session::Authenticated;
        }
    }
    Session::Indeterminate
}

fn verify(cookie: &str) -> io::Result<Session> {
    let header = cookie_header(cookie)?;
    let client = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| io::Error::other("HTTP client unavailable"))?;
    let response = client
        .get(ENDPOINT)
        .header(COOKIE, header)
        .header(ACCEPT, "application/json")
        .header(CACHE_CONTROL, "no-store")
        .send()
        .map_err(|_| io::Error::other("Session verification request failed"))?;
    let status = response.status();
    if !status.is_success() {
        return Ok(classify(status, None));
    }
    let body = response.json::<serde_json::Value>().ok();
    Ok(classify(status, body.as_ref()))
}

pub fn doctor() -> io::Result<()> {
    match credential()?.get_password() {
        Ok(_) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(io::Error::other("Credential store unavailable")),
    }
}

pub fn check(action: Action) -> io::Result<Session> {
    let entry = credential()?;
    match action {
        Action::Login => {
            let cookie = rpassword::prompt_password("Paste your Yuque Cookie header (hidden): ")?;
            let state = verify(&cookie)?;
            if state == Session::Authenticated {
                entry
                    .set_password(&cookie)
                    .map_err(|_| io::Error::other("Could not store credential"))?;
            }
            Ok(state)
        }
        Action::Status => match entry.get_password() {
            Ok(cookie) => verify(&cookie),
            Err(keyring::Error::NoEntry) => Ok(Session::Unauthenticated),
            Err(_) => Err(io::Error::other("Could not read credential")),
        },
        Action::Logout => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(Session::Unauthenticated),
            Err(_) => Err(io::Error::other("Could not delete credential")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn response_requires_explicit_identity() {
        let valid = json!({"data":{"id":1,"login":"user"}});
        assert_eq!(
            classify(StatusCode::OK, Some(&valid)),
            Session::Authenticated
        );
        for invalid in [
            json!({}),
            json!({"data":[]}),
            json!({"data":{"id":0,"login":"user"}}),
            json!({"data":{"id":1,"login":" "}}),
        ] {
            assert_eq!(
                classify(StatusCode::OK, Some(&invalid)),
                Session::Indeterminate
            );
        }
        assert_eq!(
            classify(StatusCode::UNAUTHORIZED, None),
            Session::Unauthenticated
        );
        for status in [
            StatusCode::FOUND,
            StatusCode::FORBIDDEN,
            StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            assert_eq!(classify(status, Some(&valid)), Session::Indeterminate);
        }
    }

    #[test]
    fn cookie_rejects_header_injection() {
        for invalid in ["", " ", "invalid", "a=b\r\nX-Test: bad"] {
            assert!(cookie_header(invalid).is_err());
        }
        assert!(cookie_header("a=b; c=d").unwrap().is_sensitive());
    }
}
