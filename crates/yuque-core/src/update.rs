//! Experimental native Lake replacement with explicit preflight and backup.
use crate::{auth, backup, http, read, write};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{io, path::Path};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn validate_body(body: &str) -> io::Result<()> {
    if !body.starts_with("<!doctype lake>") || body.trim() == "<!doctype lake>" {
        return Err(invalid(
            "Expected native Lake document, not Markdown or HTML",
        ));
    }
    Ok(())
}

fn plan(snapshot: &Value) -> io::Result<u64> {
    let edit = &snapshot["edit"];
    if edit["format"] != "lake" {
        return Err(invalid("Only Lake documents are supported"));
    }
    let current = edit["body_asl"].as_str().filter(|s| !s.is_empty());
    let draft = edit["body_draft_asl"].as_str();
    if current.is_none() || draft.is_none() || current != draft {
        return Err(io::Error::other(
            "Missing or divergent draft; refusing replacement",
        ));
    }
    if !matches_published(&snapshot["published"], current.unwrap_or_default()) {
        return Err(io::Error::other(
            "Published content differs from edit content",
        ));
    }
    if snapshot["published"]["title"] != edit["title"] {
        return Err(io::Error::other("Published and edit titles differ"));
    }
    edit["draft_version"]
        .as_u64()
        .ok_or_else(|| io::Error::other("Missing draft version"))
}

fn matches_published(published: &Value, body: &str) -> bool {
    ["content", "body_asl", "body"]
        .iter()
        .filter_map(|key| published[*key].as_str())
        .find(|text| !text.is_empty())
        == Some(body)
}

fn check_status(status: StatusCode, phase: &str) -> io::Result<()> {
    if status.is_success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{phase} HTTP {}; inspect document before retrying",
        status.as_u16()
    )))
}

fn verify_published(result: io::Result<Value>, previous: &Value, body: &str) -> io::Result<()> {
    if result.is_ok_and(|result| {
        result["title"] == previous["title"]
            && result["format"] == "lake"
            && matches_published(&result, body)
    }) {
        return Ok(());
    }
    Err(io::Error::other(
        "Publish outcome not verified; inspect document and backup before retrying",
    ))
}

pub fn update(
    book: u64,
    doc: u64,
    path: &Path,
    backup_path: &Path,
    apply: bool,
) -> io::Result<String> {
    if book == 0 || doc == 0 || backup_path.try_exists()? {
        return Err(invalid("Expected positive IDs and a new backup path"));
    }
    let body = write::load(path)?;
    validate_body(&body)?;
    let cookie = auth::stored_cookie()?;
    let snapshot = backup::capture(&cookie, book, doc)?;
    let version = plan(&snapshot)?;
    if !apply {
        return Ok(json!({"book_id":book,"doc_id":doc,"draft_version":version,"dry_run":true,"changed":snapshot["edit"]["body_asl"].as_str()!=Some(&body)}).to_string());
    }
    if snapshot["edit"]["body_asl"].as_str() == Some(&body) {
        return Err(invalid("No content change"));
    }
    backup::persist(backup_path, &serde_json::to_vec(&snapshot)?)?;
    if backup::capture(&cookie, book, doc)? != snapshot {
        return Err(io::Error::other(
            "Document changed since backup; refusing update",
        ));
    }
    let payload = json!({
        "id":doc,
        "body_asl":body,
        "body_draft_asl":body,
        "format":"lake",
        "save_type":"user",
        "draft_version":version
    });
    let (status, _) = http::save_lake(&cookie, doc, &payload)?;
    check_status(status, "Draft save")?;
    let saved = backup::edit(&cookie, book, doc)
        .map_err(|_| io::Error::other("Draft save uncertain; not publishing"))?;
    if saved["body_draft_asl"].as_str() != Some(&body)
        || saved["title"] != snapshot["edit"]["title"]
        || saved["format"] != "lake"
    {
        return Err(io::Error::other("Draft readback mismatch; not publishing"));
    }
    let latest = backup::capture(&cookie, book, doc)
        .map_err(|_| io::Error::other("Prepublish check failed; not publishing"))?;
    if latest["published"] != snapshot["published"] || latest["edit"] != saved {
        return Err(io::Error::other(
            "Document changed before publish; not publishing",
        ));
    }
    let (status, _) = http::publish(&cookie, doc)?;
    check_status(status, "Publish")?;
    let result =
        http::get(&cookie, http::Route::Doc { book, doc }).and_then(|(status, response)| {
            read::project(read::Query::Doc { book, doc }, status, response.as_ref())
        });
    verify_published(result, &snapshot["published"], &body)?;
    Ok(json!({"book_id":book,"doc_id":doc,"verified":true}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_content_cannot_be_masked_by_secondary_field() {
        let published = json!({"content":"changed","body_asl":"old"});
        assert!(!matches_published(&published, "old"));
        assert!(matches_published(&published, "changed"));
        assert!(check_status(StatusCode::CONFLICT, "Draft save").is_err());
    }

    #[test]
    fn publish_readback_failure_is_always_an_uncertain_outcome() {
        let previous = json!({"title":"Example","format":"lake","content":"old"});
        let expected = json!({"title":"Example","format":"lake","content":"new"});
        assert!(verify_published(Ok(expected.clone()), &previous, "new").is_ok());

        let mut wrong_title = expected.clone();
        wrong_title["title"] = json!("Other");
        let mut wrong_format = expected;
        wrong_format["format"] = json!("markdown");
        for result in [
            Err(io::Error::new(io::ErrorKind::TimedOut, "timeout")),
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "expired")),
            Err(io::Error::other("invalid response")),
            Ok(previous.clone()),
            Ok(wrong_title),
            Ok(wrong_format),
        ] {
            let error = verify_published(result, &previous, "new").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Other);
            assert_eq!(
                error.to_string(),
                "Publish outcome not verified; inspect document and backup before retrying"
            );
        }
    }

    #[test]
    fn validates_lake_input_without_snapshot() {
        for body in ["", "# Markdown", "<html></html>", "<!doctype lake>  "] {
            assert_eq!(
                validate_body(body).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        assert!(validate_body("<!doctype lake><p>new</p>").is_ok());
    }

    #[test]
    fn plan_rejects_unpublished_changes() {
        let mut s = json!({"published":{"title":"Example","content":"old"},"edit":{"title":"Example","format":"lake","draft_version":0,"body_asl":"old","body_draft_asl":"old"}});
        assert_eq!(plan(&s).unwrap(), 0);
        s["published"]["content"] = json!("other");
        assert!(plan(&s).is_err());
        s["published"]["content"] = json!("old");
        s["edit"]["body_draft_asl"] = json!("other");
        assert!(plan(&s).is_err());
    }
}
