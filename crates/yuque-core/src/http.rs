use reqwest::{
    StatusCode,
    blocking::Client,
    header::{ACCEPT, CACHE_CONTROL, COOKIE, HeaderValue},
    redirect::Policy,
};
use serde_json::Value;
use std::{io, time::Duration};

#[derive(Clone, Copy)]
pub(crate) enum Route {
    User,
    Books,
}

impl Route {
    fn url(self) -> &'static str {
        match self {
            Self::User => "https://www.yuque.com/api/mine",
            Self::Books => "https://www.yuque.com/api/mine/books",
        }
    }
}

pub(crate) fn cookie_header(cookie: &str) -> io::Result<HeaderValue> {
    if cookie.trim().is_empty() || !cookie.contains('=') || cookie.contains(['\r', '\n']) {
        return Err(io::Error::other("Invalid Cookie header"));
    }
    let mut value =
        HeaderValue::from_str(cookie).map_err(|_| io::Error::other("Invalid Cookie header"))?;
    value.set_sensitive(true);
    Ok(value)
}

pub(crate) fn get(cookie: &str, route: Route) -> io::Result<(StatusCode, Option<Value>)> {
    let header = cookie_header(cookie)?;
    let client = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| io::Error::other("HTTP client unavailable"))?;
    let response = client
        .get(route.url())
        .header(COOKIE, header)
        .header(ACCEPT, "application/json")
        .header(CACHE_CONTROL, "no-store")
        .send()
        .map_err(|_| io::Error::other("Yuque request failed"))?;
    let status = response.status();
    let body = if status.is_success() {
        response.json::<Value>().ok()
    } else {
        None
    };
    Ok((status, body))
}
