//! Explicit, single-attempt document creation.
use crate::{auth, http, read};
use pulldown_cmark::{Options, Parser, TextMergeStream};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

// Bound local input as well as the existing HTTP response budget.
pub(crate) const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn payload(book: u64, title: &str, body: &str) -> io::Result<Value> {
    if book == 0 || title.trim().is_empty() || body.trim().is_empty() {
        return Err(invalid(
            "Expected a book ID, nonempty title and Markdown body",
        ));
    }
    Ok(json!({
        "book_id": book,
        "title": title,
        "format": "markdown",
        "body": body,
        "body_draft": body,
        "public": 0,
        "insert_to_catalog": true,
        "action": "appendByDocs",
        "target_uuid": ""
    }))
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

pub(crate) fn load_reader(reader: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    reader.take(MAX_BODY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(invalid("Input file exceeds size limit"));
    }
    let text = String::from_utf8(bytes).map_err(|_| invalid("Expected UTF-8 input"))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

fn created_id(body: Option<&Value>, book: u64) -> io::Result<u64> {
    let unknown = || io::Error::other("Create outcome unknown; inspect book before retrying");
    let body = body.ok_or_else(unknown)?;
    let doc = body.get("data").unwrap_or(body);
    if let Some(actual) = doc.get("book_id")
        && actual.as_u64() != Some(book)
    {
        return Err(unknown());
    }
    doc["id"].as_u64().filter(|id| *id > 0).ok_or_else(unknown)
}

fn equivalent(actual: &str, expected: &str) -> bool {
    let actual = actual.replace("\r\n", "\n");
    let expected = expected.replace("\r\n", "\n");
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    TextMergeStream::new(Parser::new_ext(&actual, options))
        .eq(TextMergeStream::new(Parser::new_ext(&expected, options)))
}

fn verify(result: &Value, title: &str, body: &str) -> bool {
    result["title"].as_str() == Some(title)
        && result["body"]
            .as_str()
            .is_some_and(|actual| equivalent(actual, body))
}

pub fn verify_existing(book: u64, doc: u64, title: &str, path: &Path) -> io::Result<String> {
    let body = load(path)?;
    let _ = payload(book, title, &body)?;
    let cookie = auth::stored_cookie()?;
    let (status, response) = http::get(&cookie, http::Route::Markdown { book, doc })?;
    let result = read::project(
        read::Query::Markdown { book, doc },
        status,
        response.as_ref(),
    )?;
    if !verify(&result, title, &body) {
        return Err(io::Error::other("Document readback not verified"));
    }
    Ok(json!({"book_id":book,"doc_id":doc,"verified":true}).to_string())
}

pub fn create(book: u64, title: &str, path: &Path) -> io::Result<Value> {
    Create {
        book_id: book,
        title: title.into(),
        markdown: load(path)?,
    }
    .execute()
}

pub fn create_from_reader(book: u64, title: &str, reader: impl Read) -> io::Result<Value> {
    Create {
        book_id: book,
        title: title.into(),
        markdown: load_reader(reader)?,
    }
    .execute()
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create {
    pub book_id: u64,
    pub title: String,
    pub markdown: String,
}

impl Create {
    pub fn execute(&self) -> io::Result<Value> {
        create_text(self.book_id, &self.title, &self.markdown)
    }
}

fn create_text(book: u64, title: &str, body: &str) -> io::Result<Value> {
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(invalid("Input file exceeds size limit"));
    }
    let payload = payload(book, title, body)?;
    let cookie = auth::stored_cookie()?;
    let (status, response) = http::create_doc(&cookie, &payload)?;
    if status == StatusCode::UNAUTHORIZED {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Not authenticated; run yuque auth login",
        ));
    }
    if !status.is_success() {
        return Err(io::Error::other(format!(
            "Create HTTP {}; inspect book before retrying",
            status.as_u16()
        )));
    }
    let doc = created_id(response.as_ref(), book)?;
    let checked =
        http::get(&cookie, http::Route::Markdown { book, doc }).and_then(|(status, body)| {
            read::project(read::Query::Markdown { book, doc }, status, body.as_ref())
        });
    if !checked.is_ok_and(|result| verify(&result, title, body)) {
        return Err(io::Error::other(format!(
            "Document {doc} created; readback not verified. Do not retry creation"
        )));
    }
    Ok(json!({"book_id":book,"doc_id":doc,"verified":true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_roundtrip_preserves_structure() {
        assert!(equivalent("# Heading\n\nText\r\n", "# Heading\nText\n\n"));
        assert!(!equivalent("# Heading\nText", "## Heading\nText"));
        assert!(!equivalent("a\n\nb", "a\nb"));
        assert!(!equivalent("a  \nb", "a\nb"));
        assert!(!equivalent("- a\n- b", "- b\n- a"));
        assert!(!equivalent("```rust\na  b\n```", "```rust\na b\n```"));
        assert!(!equivalent("[a](https://a.test)", "[a](https://b.test)"));
        assert!(!equivalent("![a](a.png)", "![a](b.png)"));
        assert!(!equivalent("- [x] a", "- [ ] a"));
        assert!(!equivalent("$x+y$", "$x-y$"));
    }

    #[test]
    fn creation_payload_is_private_and_explicit() {
        let data = payload(7, "Example", "# Body").unwrap();
        assert_eq!(data["public"], 0);
        assert_eq!(data["book_id"], 7);
        assert_eq!(data["format"], "markdown");
        assert_eq!(data["body"], data["body_draft"]);
        assert!(payload(0, "Example", "# Body").is_err());
        assert!(payload(7, " ", "# Body").is_err());
        assert!(payload(7, "Example", "").is_err());
    }

    #[test]
    fn creation_response_checks_identity_and_readback() {
        assert_eq!(
            created_id(Some(&json!({"data":{"id":8,"book_id":7}})), 7).unwrap(),
            8
        );
        assert!(created_id(Some(&json!({"data":{"id":8,"book_id":9}})), 7).is_err());
        assert!(created_id(Some(&json!({"data":{"id":0}})), 7).is_err());
        let result = json!({"title":"Example","body":"a\nb"});
        assert!(verify(&result, "Example", "a\r\nb"));
        assert!(!verify(&result, "Example", "different"));
    }
}
