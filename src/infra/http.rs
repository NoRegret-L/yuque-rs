use crate::core::ports::Route;
use reqwest::{
    Method, StatusCode,
    blocking::Client,
    header::{ACCEPT, CACHE_CONTROL, COOKIE, HeaderValue},
    redirect::Policy,
};
use serde_json::Value;
use std::{
    io::{self, Read},
    sync::OnceLock,
    time::Duration,
};

// Explicit resource budget, not a document-format or pagination assumption.
const MAX_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;

impl Route<'_> {
    fn url(self) -> String {
        match self {
            Self::User => "https://www.yuque.com/api/mine".into(),
            Self::Books => "https://www.yuque.com/api/mine/books".into(),
            Self::Search { query, page } => {
                let mut url = reqwest::Url::parse("https://www.yuque.com/api/zsearch")
                    .expect("fixed search URL");
                url.query_pairs_mut()
                    .append_pair("q", query)
                    .append_pair("type", "content")
                    .append_pair("scope", "/")
                    .append_pair("p", &page.to_string())
                    .append_pair("sence", "searchPage");
                url.into()
            }
            Self::Toc(book) => format!("https://www.yuque.com/api/catalog_nodes?book_id={book}"),
            Self::Docs(book) => format!("https://www.yuque.com/api/docs?book_id={book}"),
            Self::Markdown { book, doc } => {
                format!(
                    "https://www.yuque.com/api/docs/{doc}?book_id={book}&mode=markdown&merge_dynamic_data=false"
                )
            }
            Self::Edit { book, doc } => {
                format!("https://www.yuque.com/api/docs/{doc}?book_id={book}&mode=edit")
            }
            Self::Doc { book, doc } => {
                format!("https://www.yuque.com/api/docs/{doc}?book_id={book}")
            }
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

pub(crate) fn get(cookie: &str, route: Route<'_>) -> io::Result<(StatusCode, Option<Value>)> {
    let header = cookie_header(cookie)?;
    let client = client()?;
    let mut request = client
        .get(route.url())
        .header(COOKIE, header)
        .header(ACCEPT, "application/json")
        .header(CACHE_CONTROL, "no-store");
    if matches!(route, Route::Markdown { .. }) {
        request = request.header("X-Requested-With", "XMLHttpRequest");
    }
    if matches!(route, Route::Edit { .. }) {
        request = request
            .header("X-Requested-With", "XMLHttpRequest")
            .header("X-CSRF-Token", csrf(cookie)?)
            .header("Referer", "https://www.yuque.com/dashboard")
            .header("User-Agent", "Mozilla/5.0");
    }
    let response = request
        .send()
        .map_err(|_| io::Error::other("Yuque request failed"))?;
    decode(response)
}

fn client() -> io::Result<Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client.clone());
    }
    let client = Client::builder()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .https_only(true)
        .no_proxy()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| io::Error::other("HTTP client unavailable"))?;
    Ok(CLIENT.get_or_init(|| client).clone())
}

fn csrf(cookie: &str) -> io::Result<HeaderValue> {
    let mut tokens = cookie.split(';').filter_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == "yuque_ctoken").then_some(value)
    });
    let token = tokens.next().filter(|value| !value.is_empty());
    let invalid = || io::Error::other("Missing or ambiguous yuque_ctoken; renew Cookie");
    let token = token.ok_or_else(invalid)?;
    if tokens.next().is_some() {
        return Err(invalid());
    }
    let mut header = HeaderValue::from_str(token).map_err(|_| invalid())?;
    header.set_sensitive(true);
    Ok(header)
}

pub(crate) fn create_doc(cookie: &str, payload: &Value) -> io::Result<(StatusCode, Option<Value>)> {
    mutate(
        cookie,
        Method::POST,
        "https://www.yuque.com/api/docs",
        payload,
    )
}

pub(crate) fn save_lake(
    cookie: &str,
    doc: u64,
    payload: &Value,
) -> io::Result<(StatusCode, Option<Value>)> {
    mutate(
        cookie,
        Method::PUT,
        &format!("https://www.yuque.com/api/docs/{doc}/content"),
        payload,
    )
}

pub(crate) fn publish(cookie: &str, doc: u64) -> io::Result<(StatusCode, Option<Value>)> {
    mutate(
        cookie,
        Method::PUT,
        &format!("https://www.yuque.com/api/docs/{doc}/publish"),
        &serde_json::json!({"id":doc}),
    )
}

fn mutate(
    cookie: &str,
    method: Method,
    url: &str,
    payload: &Value,
) -> io::Result<(StatusCode, Option<Value>)> {
    let header = cookie_header(cookie)?;
    let token = csrf(cookie)?;
    let response = client()?
        .request(method, url)
        .header(COOKIE, header)
        .header(ACCEPT, "application/json")
        .header("X-CSRF-Token", token)
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Origin", "https://www.yuque.com")
        .header("Referer", "https://www.yuque.com/dashboard")
        .header("User-Agent", "Mozilla/5.0")
        .json(payload)
        .send()
        .map_err(|_| io::Error::other("Write outcome unknown; inspect document before retrying"))?;
    decode(response)
        .map_err(|_| io::Error::other("Write outcome unknown; inspect document before retrying"))
}

fn decode(response: reqwest::blocking::Response) -> io::Result<(StatusCode, Option<Value>)> {
    let status = response.status();
    let body = if status.is_success() {
        bounded_json(response, MAX_RESPONSE_BYTES)?
    } else {
        None
    };
    Ok((status, body))
}

fn bounded_json(reader: impl Read, limit: u64) -> io::Result<Option<Value>> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| io::Error::other("Could not read Yuque response"))?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("Yuque response exceeds size limit"));
    }
    Ok(serde_json::from_slice(&bytes).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_rejects_header_injection() {
        for invalid in ["", " ", "invalid", "a=b\r\nX-Test: bad"] {
            assert!(cookie_header(invalid).is_err());
        }
        assert!(cookie_header("a=b; c=d").unwrap().is_sensitive());
    }

    #[test]
    fn csrf_requires_single_nonempty_cookie() {
        let token = csrf("session=example; yuque_ctoken=abc=").unwrap();
        assert!(token.is_sensitive());
        assert_eq!(token.to_str().unwrap(), "abc=");
        for invalid in ["a=b", "yuque_ctoken=", "yuque_ctoken=a; yuque_ctoken=b"] {
            assert!(csrf(invalid).is_err());
        }
    }

    #[test]
    fn response_budget_rejects_truncation() {
        assert!(bounded_json(&b"{}"[..], 2).unwrap().is_some());
        assert!(bounded_json(&b"{} "[..], 2).is_err());
        assert!(bounded_json(&b"x"[..], 2).unwrap().is_none());
    }

    #[test]
    fn search_query_cannot_change_host_or_parameters() {
        let url = Route::Search {
            query: "中文 &p=9#fragment",
            page: 2,
        }
        .url();
        let url = reqwest::Url::parse(&url).unwrap();
        assert_eq!(url.host_str(), Some("www.yuque.com"));
        assert_eq!(url.fragment(), None);
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(pairs["q"], "中文 &p=9#fragment");
        assert_eq!(pairs["p"], "2");
    }
}
