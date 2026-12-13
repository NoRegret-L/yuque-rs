use crate::infra::{
    credentials,
    http::{self, Route},
};
use reqwest::StatusCode;
use std::io;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Session {
    Authenticated,
    Unauthenticated,
    Indeterminate,
}

impl Session {
    pub fn json(self) -> serde_json::Value {
        serde_json::json!({"state": self.as_str()})
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Authenticated => "authenticated",
            Self::Unauthenticated => "unauthenticated",
            Self::Indeterminate => "indeterminate",
        }
    }
}

pub(crate) fn classify(status: StatusCode, body: Option<&serde_json::Value>) -> Session {
    if status == StatusCode::UNAUTHORIZED {
        return Session::Unauthenticated;
    }
    if !status.is_success() {
        return Session::Indeterminate;
    }
    if let Some(user) = body.and_then(|value| value.get("data"))
        && user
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
    Session::Indeterminate
}

fn verify(cookie: &str) -> io::Result<Session> {
    let (status, body) = http::get(cookie, Route::User)?;
    Ok(classify(status, body.as_ref()))
}

pub fn doctor() -> io::Result<()> {
    credentials::doctor()
}

pub fn login(cookie: &str) -> io::Result<Session> {
    let state = verify(cookie)?;
    if state == Session::Authenticated {
        credentials::store(cookie)?;
    }
    Ok(state)
}

pub fn status() -> io::Result<Session> {
    match credentials::read()? {
        Some(cookie) => verify(&cookie),
        None => Ok(Session::Unauthenticated),
    }
}

pub fn logout() -> io::Result<Session> {
    credentials::remove()?;
    Ok(Session::Unauthenticated)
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
            assert!(http::cookie_header(invalid).is_err());
        }
        assert!(http::cookie_header("a=b; c=d").unwrap().is_sensitive());
    }
}
