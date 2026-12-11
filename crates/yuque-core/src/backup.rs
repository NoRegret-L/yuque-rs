//! Read-only snapshots; never replace existing local files.
use crate::{auth, http, read};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{self, Read, Seek, Write},
    path::Path,
};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn edit_fields(book: u64, doc: u64, body: Option<&Value>) -> io::Result<Value> {
    let invalid = || io::Error::other("Incomplete or mismatched edit snapshot");
    let data = body
        .and_then(|value| value.get("data"))
        .ok_or_else(invalid)?;
    if data["id"].as_u64() != Some(doc)
        || data
            .get("book_id")
            .is_some_and(|id| id.as_u64() != Some(book))
        || data["draft_version"].as_u64().is_none()
        || !data["format"].is_string()
        || !["body_asl", "body_draft_asl", "body", "body_draft"]
            .iter()
            .any(|key| data[*key].is_string())
    {
        return Err(invalid());
    }
    let fields = [
        "id",
        "title",
        "format",
        "slug",
        "updated_at",
        "content_updated_at",
        "body_asl",
        "body_draft_asl",
        "body",
        "body_draft",
    ];
    let mut result = json!({"draft_version": data["draft_version"]});
    for key in fields {
        if let Some(value) = data.get(key).and_then(Value::as_str) {
            result[key] = json!(value);
        }
    }
    result["id"] = json!(doc);
    Ok(result)
}

fn snapshot(book: u64, doc: u64, published: Value, edit: Value) -> io::Result<Value> {
    if published["id"].as_u64() != Some(doc)
        || edit["id"].as_u64() != Some(doc)
        || published["format"] != edit["format"]
        || !["body", "content", "body_asl", "content_html"]
            .iter()
            .any(|key| {
                published[*key]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
            })
    {
        return Err(io::Error::other(
            "Incomplete or mismatched published snapshot",
        ));
    }
    Ok(json!({
        "schema_version": 1,
        "book_id": book,
        "doc_id": doc,
        "published": published,
        "edit": edit
    }))
}

pub(crate) fn persist(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    file.rewind()?;
    let mut check = Vec::new();
    file.take(bytes.len() as u64 + 1).read_to_end(&mut check)?;
    if check != bytes {
        return Err(io::Error::other("Backup readback mismatch"));
    }
    Ok(())
}

pub fn create(book: u64, doc: u64, path: &Path) -> io::Result<String> {
    if book == 0 || doc == 0 {
        return Err(invalid("Expected positive resource IDs"));
    }
    if path.try_exists()? {
        return Err(invalid("Backup already exists; choose a new path"));
    }
    let cookie = auth::stored_cookie()?;
    let data = capture(&cookie, book, doc)?;
    let bytes = serde_json::to_vec(&data)?;
    persist(path, &bytes)?;
    Ok(json!({"book_id":book,"doc_id":doc,"bytes":bytes.len(),"verified":true}).to_string())
}

pub(crate) fn capture(cookie: &str, book: u64, doc: u64) -> io::Result<Value> {
    let (status, body) = http::get(cookie, http::Route::Doc { book, doc })?;
    let published = read::project(read::Query::Doc { book, doc }, status, body.as_ref())?;
    let edit = edit(cookie, book, doc)?;
    snapshot(book, doc, published, edit)
}

pub(crate) fn edit(cookie: &str, book: u64, doc: u64) -> io::Result<Value> {
    let (status, body) = http::get(cookie, http::Route::Edit { book, doc })?;
    if status == StatusCode::UNAUTHORIZED {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Not authenticated; run yuque auth login",
        ));
    }
    if !status.is_success() {
        return Err(io::Error::other(format!(
            "Edit snapshot HTTP {}",
            status.as_u16()
        )));
    }
    edit_fields(book, doc, body.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_snapshot_excludes_credentials_and_checks_revision() {
        let body = json!({"data":{"id":7,"book_id":2,"format":"lake","draft_version":0,"body_asl":"draft","joinToken":"secret","serializer":{"token":"secret"}}});
        let edit = edit_fields(2, 7, Some(&body)).unwrap();
        assert_eq!(edit["body_asl"], "draft");
        assert_eq!(edit["draft_version"], 0);
        assert!(!edit.to_string().contains("secret"));
        assert!(edit_fields(3, 7, Some(&body)).is_err());
        assert!(edit_fields(2, 8, Some(&body)).is_err());
        let missing = json!({"data":{"id":7,"format":"lake","body_asl":"draft"}});
        assert!(edit_fields(2, 7, Some(&missing)).is_err());
    }

    #[test]
    fn backup_never_replaces_file() {
        let path = std::env::temp_dir().join(format!("yuque-backup-test-{}", std::process::id()));
        persist(&path, b"first").unwrap();
        assert!(persist(&path, b"second").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        std::fs::remove_file(path).unwrap();
    }
}
