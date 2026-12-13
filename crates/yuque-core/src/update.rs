//! Experimental native Lake replacement with explicit preflight and backup.
use crate::{auth, backup, http, lake, read, write};
use reqwest::StatusCode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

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
    if snapshot["published"]["title"].as_str().is_none()
        || snapshot["published"]["title"] != edit["title"]
    {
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
        previous["title"].is_string()
            && result["title"] == previous["title"]
            && result["format"] == "lake"
            && matches_published(&result, body)
    }) {
        return Ok(());
    }
    Err(io::Error::other(
        "Publish outcome not verified; inspect document and backup before retrying",
    ))
}

fn prepared(snapshot: &Value, book: u64, doc: u64) -> io::Result<Value> {
    let version = plan(snapshot)?;
    let body = snapshot["edit"]["body_asl"]
        .as_str()
        .ok_or_else(|| invalid("Missing Lake body"))?;
    validate_body(body)?;
    Ok(json!({
        "book_id": book,
        "doc_id": doc,
        "title": snapshot["edit"]["title"],
        "draft_version": version,
        "body_sha256": lake::digest(body),
        "nodes": lake::index_json(body).ok(),
        "lake": body
    }))
}

pub fn prepare(book: u64, doc: u64) -> io::Result<Value> {
    if book == 0 || doc == 0 {
        return Err(invalid("Expected positive resource IDs"));
    }
    let cookie = auth::stored_cookie()?;
    let snapshot = backup::capture(&cookie, book, doc)?;
    prepared(&snapshot, book, doc)
}

// Stable per-user storage; no AI-supplied filesystem paths.
fn state_dir() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA");
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME");
    let base = base
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_dir())
        .ok_or_else(|| invalid("Missing private user data directory"))?;
    let path = base.join(".yuque-rs");
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    match builder.create(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(invalid("Unsafe user data directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(invalid("User data directory is not private"));
        }
    }
    Ok(path)
}

fn document_lock(dir: &Path, book: u64, doc: u64) -> io::Result<File> {
    let path = dir.join(format!("document-{book}-{doc}.lock"));
    if fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_file()) {
        return Err(invalid("Unsafe document lock"));
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    file.try_lock()
        .map_err(|_| invalid("Document is locked by another local operation"))?;
    Ok(file)
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditRequest {
    pub book_id: u64,
    pub doc_id: u64,
    /// Copy from the same prepare result.
    pub draft_version: u64,
    /// Complete original Lake SHA256, not a node hash.
    pub body_sha256: String,
    /// All targets refer to the original snapshot; fragments are native Lake.
    pub operations: Vec<lake::Operation>,
}

impl EditRequest {
    pub fn validate(&self) -> io::Result<()> {
        if self.book_id == 0
            || self.doc_id == 0
            || self.body_sha256.len() != 64
            || !self
                .body_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || self.operations.is_empty()
        {
            return Err(invalid("Invalid Lake edit request or document identity"));
        }
        // Count the actual wire representation without allocating a second JSON buffer.
        let mut budget = InputBudget(write::MAX_BODY_BYTES);
        serde_json::to_writer(&mut budget, self)
            .map_err(|_| invalid("Document input exceeds size limit"))
    }
}

struct InputBudget(u64);

impl io::Write for InputBudget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| invalid("Document input exceeds size limit"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn bound_edit(snapshot: &Value, book: u64, doc: u64, request: &EditRequest) -> io::Result<String> {
    if request.book_id != book
        || request.doc_id != doc
        || snapshot["book_id"].as_u64() != Some(book)
        || snapshot["doc_id"].as_u64() != Some(doc)
        || plan(snapshot)? != request.draft_version
    {
        return Err(invalid("Stale or mismatched document revision"));
    }
    let body = snapshot["edit"]["body_asl"]
        .as_str()
        .ok_or_else(|| invalid("Missing Lake"))?;
    validate_body(body)?;
    lake::edit(body, &request.body_sha256, &request.operations)
}

fn edit_request(book: u64, doc: u64, reader: impl Read) -> io::Result<EditRequest> {
    let request: EditRequest = serde_json::from_str(&write::load_reader(reader)?)
        .map_err(|_| invalid("Expected Lake edit JSON"))?;
    if request.book_id != book || request.doc_id != doc {
        return Err(invalid("Invalid Lake edit request or document identity"));
    }
    Ok(request)
}

pub fn edit_from_reader(book: u64, doc: u64, reader: impl Read) -> io::Result<Value> {
    apply_edit(edit_request(book, doc, reader)?)
}

pub fn apply_edit(request: EditRequest) -> io::Result<Value> {
    request.validate()?;
    let book = request.book_id;
    let doc = request.doc_id;
    let dir = state_dir()?;
    let _lock = document_lock(&dir, book, doc)?;
    let cookie = auth::stored_cookie()?;
    let snapshot = backup::capture(&cookie, book, doc)?;
    let body = bound_edit(&snapshot, book, doc, &request)?;
    let version = plan(&snapshot)?;
    let backup_id = new_backup_id(book, doc)?;
    let backup_path = dir.join(&backup_id);
    let mut remote = RemoteUpdate {
        cookie: &cookie,
        book,
        doc,
        backup_path: &backup_path,
    };
    apply_update(&mut remote, &snapshot, &body, doc, version)?;
    Ok(
        json!({"book_id":book,"doc_id":doc,"verified":true,"backup":backup_path,"backup_id":backup_id}),
    )
}

fn new_backup_id(book: u64, doc: u64) -> io::Result<String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    Ok(format!(
        "backup-{book}-{doc}-{stamp}-{}.json",
        std::process::id()
    ))
}

fn expected_revision(
    snapshot: &Value,
    book: u64,
    doc: u64,
    version: u64,
    hash: &str,
) -> io::Result<()> {
    if snapshot["book_id"].as_u64() != Some(book)
        || snapshot["doc_id"].as_u64() != Some(doc)
        || plan(snapshot)? != version
        || !snapshot["edit"]["body_asl"]
            .as_str()
            .is_some_and(|body| lake::digest(body) == hash)
    {
        return Err(invalid(
            "Stale document revision; prepare again before retrying",
        ));
    }
    Ok(())
}

fn restore_body(snapshot: &Value, book: u64, doc: u64) -> io::Result<&str> {
    if snapshot["schema_version"].as_u64() != Some(1)
        || snapshot["book_id"].as_u64() != Some(book)
        || snapshot["doc_id"].as_u64() != Some(doc)
        || snapshot["published"]["id"].as_u64() != Some(doc)
        || snapshot["edit"]["id"].as_u64() != Some(doc)
        || snapshot["published"]["format"] != "lake"
    {
        return Err(invalid("Backup identity or schema mismatch"));
    }
    plan(snapshot)?;
    let body = snapshot["edit"]["body_asl"]
        .as_str()
        .ok_or_else(|| invalid("Backup has no Lake body"))?;
    if body.len() as u64 > write::MAX_BODY_BYTES {
        return Err(invalid("Backup Lake body exceeds size limit"));
    }
    validate_body(body)?;
    Ok(body)
}

const MAX_BACKUP_BYTES: u64 = 64 * 1024 * 1024;

fn read_backup(path: &Path) -> io::Result<Value> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_BACKUP_BYTES {
        return Err(invalid(
            "Backup must be a regular file no larger than 64 MiB",
        ));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Backup must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BACKUP_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BACKUP_BYTES {
        return Err(invalid("Backup exceeds size limit"));
    }
    serde_json::from_slice(&bytes).map_err(|_| invalid("Invalid backup JSON"))
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreRequest {
    pub book_id: u64,
    pub doc_id: u64,
    /// Managed backup ID returned by edit or restore; never a filesystem path.
    pub backup_id: String,
    /// Current revision from a fresh prepare result.
    pub draft_version: u64,
    pub body_sha256: String,
}

fn validate_restore_revision(book: u64, doc: u64, hash: &str) -> io::Result<()> {
    if book == 0
        || doc == 0
        || hash.len() != 64
        || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(invalid("Invalid restore identity or revision"));
    }
    Ok(())
}

fn managed_backup_name(book: u64, doc: u64, id: &str) -> io::Result<&str> {
    let prefix = format!("backup-{book}-{doc}-");
    let suffix = id
        .strip_prefix(&prefix)
        .and_then(|value| value.strip_suffix(".json"))
        .ok_or_else(|| invalid("Invalid managed backup ID"))?;
    let (stamp, pid) = suffix
        .split_once('-')
        .ok_or_else(|| invalid("Invalid managed backup ID"))?;
    if stamp.is_empty()
        || pid.is_empty()
        || !stamp.bytes().all(|byte| byte.is_ascii_digit())
        || !pid.bytes().all(|byte| byte.is_ascii_digit())
        || stamp.parse::<u128>().is_err()
        || pid.parse::<u32>().is_err()
    {
        return Err(invalid("Invalid managed backup ID"));
    }
    Ok(id)
}

pub fn restore_managed(request: RestoreRequest) -> io::Result<Value> {
    validate_restore_revision(request.book_id, request.doc_id, &request.body_sha256)?;
    let name = managed_backup_name(request.book_id, request.doc_id, &request.backup_id)?;
    let path = state_dir()?.join(name);
    restore_from_path(
        request.book_id,
        request.doc_id,
        &path,
        request.draft_version,
        &request.body_sha256,
    )
}

/// Restore a checked snapshot. Only the local CLI may supply an explicit path.
pub fn restore_from_path(
    book: u64,
    doc: u64,
    path: &Path,
    expected_version: u64,
    expected_hash: &str,
) -> io::Result<Value> {
    validate_restore_revision(book, doc, expected_hash)?;
    let dir = state_dir()?;
    let _lock = document_lock(&dir, book, doc)?;
    let saved = read_backup(path)?;
    let body = restore_body(&saved, book, doc)?;
    let cookie = auth::stored_cookie()?;
    let current = backup::capture(&cookie, book, doc)?;
    expected_revision(&current, book, doc, expected_version, expected_hash)?;
    if current["edit"]["title"] != saved["edit"]["title"] {
        return Err(invalid("Backup title differs from current document"));
    }
    if current["edit"]["body_asl"].as_str() == Some(body) {
        return Err(invalid("No content change"));
    }
    let version = plan(&current)?;
    let backup_id = new_backup_id(book, doc)?;
    let backup_path = dir.join(&backup_id);
    let mut remote = RemoteUpdate {
        cookie: &cookie,
        book,
        doc,
        backup_path: &backup_path,
    };
    apply_update(&mut remote, &current, body, doc, version)?;
    Ok(json!({
        "book_id":book,
        "doc_id":doc,
        "restored":true,
        "verified":true,
        "pre_restore_backup":backup_path,
        "backup_id":backup_id
    }))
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
    let _lock = if apply {
        Some(document_lock(&state_dir()?, book, doc)?)
    } else {
        None
    };
    let cookie = auth::stored_cookie()?;
    let snapshot = backup::capture(&cookie, book, doc)?;
    let version = plan(&snapshot)?;
    if !apply {
        return Ok(json!({"book_id":book,"doc_id":doc,"draft_version":version,"dry_run":true,"changed":snapshot["edit"]["body_asl"].as_str()!=Some(&body)}).to_string());
    }
    if snapshot["edit"]["body_asl"].as_str() == Some(&body) {
        return Err(invalid("No content change"));
    }
    let mut remote = RemoteUpdate {
        cookie: &cookie,
        book,
        doc,
        backup_path,
    };
    apply_update(&mut remote, &snapshot, &body, doc, version)?;
    Ok(json!({"book_id":book,"doc_id":doc,"verified":true}).to_string())
}

trait UpdateIo {
    fn persist(&mut self, snapshot: &Value) -> io::Result<()>;
    fn capture(&mut self) -> io::Result<Value>;
    fn save(&mut self, payload: &Value) -> io::Result<StatusCode>;
    fn edit(&mut self) -> io::Result<Value>;
    fn publish(&mut self) -> io::Result<StatusCode>;
    fn published(&mut self) -> io::Result<Value>;
}

struct RemoteUpdate<'a> {
    cookie: &'a str,
    book: u64,
    doc: u64,
    backup_path: &'a Path,
}

impl UpdateIo for RemoteUpdate<'_> {
    fn persist(&mut self, snapshot: &Value) -> io::Result<()> {
        backup::persist(self.backup_path, &serde_json::to_vec(snapshot)?)
    }

    fn capture(&mut self) -> io::Result<Value> {
        backup::capture(self.cookie, self.book, self.doc)
    }

    fn save(&mut self, payload: &Value) -> io::Result<StatusCode> {
        http::save_lake(self.cookie, self.doc, payload).map(|(status, _)| status)
    }

    fn edit(&mut self) -> io::Result<Value> {
        backup::edit(self.cookie, self.book, self.doc)
    }

    fn publish(&mut self) -> io::Result<StatusCode> {
        http::publish(self.cookie, self.doc).map(|(status, _)| status)
    }

    fn published(&mut self) -> io::Result<Value> {
        let (status, response) = http::get(
            self.cookie,
            http::Route::Doc {
                book: self.book,
                doc: self.doc,
            },
        )?;
        read::project(
            read::Query::Doc {
                book: self.book,
                doc: self.doc,
            },
            status,
            response.as_ref(),
        )
    }
}

fn apply_update(
    remote: &mut impl UpdateIo,
    snapshot: &Value,
    body: &str,
    doc: u64,
    version: u64,
) -> io::Result<()> {
    remote.persist(snapshot)?;
    if remote.capture()? != *snapshot {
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
    check_status(remote.save(&payload)?, "Draft save")?;
    let saved = remote
        .edit()
        .map_err(|_| io::Error::other("Draft save uncertain; not publishing"))?;
    if saved["body_draft_asl"].as_str() != Some(body)
        || saved["title"] != snapshot["edit"]["title"]
        || saved["format"] != "lake"
    {
        return Err(io::Error::other("Draft readback mismatch; not publishing"));
    }
    let latest = remote
        .capture()
        .map_err(|_| io::Error::other("Prepublish check failed; not publishing"))?;
    if latest["published"] != snapshot["published"] || latest["edit"] != saved {
        return Err(io::Error::other(
            "Document changed before publish; not publishing",
        ));
    }
    check_status(remote.publish()?, "Publish")?;
    verify_published(remote.published(), &snapshot["published"], body)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ScriptedUpdate {
        calls: Vec<&'static str>,
        fail_at: Option<usize>,
        conflict_at: Option<usize>,
        snapshot: Value,
    }

    impl ScriptedUpdate {
        fn step(&mut self, name: &'static str) -> io::Result<()> {
            self.calls.push(name);
            if self.fail_at == Some(self.calls.len()) {
                return Err(io::Error::other("injected failure"));
            }
            Ok(())
        }

        fn saved(&self) -> Value {
            let mut edit = self.snapshot["edit"].clone();
            edit["body_draft_asl"] = json!("new");
            edit
        }
    }

    impl UpdateIo for ScriptedUpdate {
        fn persist(&mut self, snapshot: &Value) -> io::Result<()> {
            assert_eq!(snapshot, &self.snapshot);
            self.step("backup")
        }

        fn capture(&mut self) -> io::Result<Value> {
            self.step("capture")?;
            let mut snapshot = self.snapshot.clone();
            if self.calls.len() > 2 {
                snapshot["edit"] = self.saved();
            }
            if self.conflict_at == Some(self.calls.len()) {
                snapshot["published"]["content"] = json!("concurrent");
            }
            Ok(snapshot)
        }

        fn save(&mut self, payload: &Value) -> io::Result<StatusCode> {
            assert_eq!(payload["id"], 7);
            assert_eq!(payload["draft_version"], 0);
            assert_eq!(payload["body_draft_asl"], "new");
            self.step("save")?;
            Ok(StatusCode::OK)
        }

        fn edit(&mut self) -> io::Result<Value> {
            self.step("edit")?;
            let mut edit = self.saved();
            if self.conflict_at == Some(self.calls.len()) {
                edit["body_draft_asl"] = json!("concurrent");
            }
            Ok(edit)
        }

        fn publish(&mut self) -> io::Result<StatusCode> {
            self.step("publish")?;
            Ok(StatusCode::OK)
        }

        fn published(&mut self) -> io::Result<Value> {
            self.step("published")?;
            Ok(json!({"title":"Example","format":"lake","content":"new"}))
        }
    }

    #[test]
    fn transaction_stops_at_first_failure_or_conflict() {
        let snapshot = json!({"published":{"title":"Example","content":"old"},"edit":{"title":"Example","format":"lake","draft_version":0,"body_asl":"old","body_draft_asl":"old"}});
        let order = [
            "backup",
            "capture",
            "save",
            "edit",
            "capture",
            "publish",
            "published",
        ];
        for failure in 1..=order.len() {
            let mut remote = ScriptedUpdate {
                calls: Vec::new(),
                fail_at: Some(failure),
                conflict_at: None,
                snapshot: snapshot.clone(),
            };
            assert!(apply_update(&mut remote, &snapshot, "new", 7, 0).is_err());
            assert_eq!(remote.calls, order[..failure]);
        }
        for conflict in [2, 4, 5] {
            let mut remote = ScriptedUpdate {
                calls: Vec::new(),
                fail_at: None,
                conflict_at: Some(conflict),
                snapshot: snapshot.clone(),
            };
            assert!(apply_update(&mut remote, &snapshot, "new", 7, 0).is_err());
            assert_eq!(remote.calls, order[..conflict]);
        }
        let mut remote = ScriptedUpdate {
            calls: Vec::new(),
            fail_at: None,
            conflict_at: None,
            snapshot: snapshot.clone(),
        };
        assert!(apply_update(&mut remote, &snapshot, "new", 7, 0).is_ok());
        assert_eq!(remote.calls, order);
    }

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
    fn prepare_binds_document_identity_revision_and_native_bytes() {
        let body = "<!doctype lake><p>text</p>";
        let mut snapshot = json!({
            "published": {"title":"Example","content":body},
            "edit": {"title":"Example","format":"lake","draft_version":3,"body_asl":body,"body_draft_asl":body}
        });
        let result = prepared(&snapshot, 2, 7).unwrap();
        assert_eq!(result["book_id"], 2);
        assert_eq!(result["doc_id"], 7);
        assert_eq!(result["draft_version"], 3);
        assert_eq!(result["lake"], body);
        assert_eq!(result["body_sha256"], lake::digest(body));
        snapshot["edit"]["body_draft_asl"] = json!("changed");
        assert!(prepared(&snapshot, 2, 7).is_err());
    }

    #[test]
    fn structured_edit_rejects_stale_revision_and_identity() {
        let body = "<!doctype lake><p id='a'>A</p><card name='image'/>";
        let snapshot = json!({
            "book_id":2,"doc_id":7,
            "published":{"title":"Example","content":body},
            "edit":{"title":"Example","format":"lake","draft_version":3,
                "body_asl":body,"body_draft_asl":body}
        });
        let mut request = json!({
            "book_id":2,"doc_id":7,"draft_version":3,"body_sha256":lake::digest(body),
            "operations":[{"op":"replace","target":{"id":"a"},"fragment":"<p id='a'>B</p>"}]
        });
        assert_eq!(
            bound_edit(
                &snapshot,
                2,
                7,
                &serde_json::from_value(request.clone()).unwrap()
            )
            .unwrap(),
            "<!doctype lake><p id='a'>B</p><card name='image'/>"
        );
        for (key, wrong) in [
            ("book_id", json!(3)),
            ("doc_id", json!(8)),
            ("draft_version", json!(4)),
            ("body_sha256", json!("stale")),
        ] {
            let previous = std::mem::replace(&mut request[key], wrong);
            assert!(
                bound_edit(
                    &snapshot,
                    2,
                    7,
                    &serde_json::from_value(request.clone()).unwrap()
                )
                .is_err()
            );
            request[key] = previous;
        }
        assert!(edit_request(2, 8, request.to_string().as_bytes()).is_err());
    }

    #[test]
    fn restore_requires_matching_identity_and_consistent_snapshot() {
        let body = "<!doctype lake><p>old</p>";
        let snapshot = json!({
            "schema_version":1,"book_id":2,"doc_id":7,
            "published":{"id":7,"title":"Example","format":"lake","content":body},
            "edit":{"id":7,"title":"Example","format":"lake","draft_version":3,
                "body_asl":body,"body_draft_asl":body}
        });
        assert_eq!(restore_body(&snapshot, 2, 7).unwrap(), body);
        assert!(restore_body(&snapshot, 3, 7).is_err());
        assert!(restore_body(&snapshot, 2, 8).is_err());
        let mut wrong_id = snapshot.clone();
        wrong_id["edit"]["id"] = json!(8);
        assert!(restore_body(&wrong_id, 2, 7).is_err());
        let mut divergent = snapshot.clone();
        divergent["edit"]["body_draft_asl"] = json!("different");
        assert!(restore_body(&divergent, 2, 7).is_err());
        let mut markdown = snapshot.clone();
        markdown["edit"]["format"] = json!("markdown");
        assert!(restore_body(&markdown, 2, 7).is_err());
    }

    #[test]
    fn restore_requires_exact_current_revision() {
        let body = "<!doctype lake><p>current</p>";
        let snapshot = json!({
            "book_id":2,"doc_id":7,
            "published":{"title":"Example","format":"lake","content":body},
            "edit":{"title":"Example","format":"lake","draft_version":4,
                "body_asl":body,"body_draft_asl":body}
        });
        let hash = lake::digest(body);
        assert!(expected_revision(&snapshot, 2, 7, 4, &hash).is_ok());
        assert!(expected_revision(&snapshot, 2, 7, 3, &hash).is_err());
        assert!(expected_revision(&snapshot, 2, 7, 4, "stale").is_err());
    }

    #[test]
    fn managed_backup_ids_are_document_bound_and_never_paths() {
        assert!(managed_backup_name(2, 7, "backup-2-7-123-456.json").is_ok());
        for id in [
            "../backup-2-7-123-456.json",
            "backup-2-8-123-456.json",
            "backup-2-7-../x.json",
            "backup-2-7-123-456.json/other",
            "backup-2-7-123-456.json:stream",
            "backup-2-7-123-456-789.json",
        ] {
            assert!(managed_backup_name(2, 7, id).is_err(), "{id}");
        }
    }

    #[test]
    fn document_lock_is_exclusive_across_processes() {
        use std::{
            process::Command,
            thread,
            time::{Duration, Instant},
        };
        let dir = std::env::temp_dir().join(format!("yuque-lock-{}-{}", std::process::id(), 7));
        fs::create_dir_all(&dir).unwrap();
        let ready = dir.join("ready");
        let release = dir.join("release");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "update::tests::lock_child_process_holds_document_lock",
                "--nocapture",
            ])
            .env("YUQUE_LOCK_TEST_DIR", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.exists() && Instant::now() < deadline && child.try_wait().unwrap().is_none() {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            ready.exists(),
            "child process did not acquire document lock"
        );
        assert!(document_lock(&dir, 2, 7).is_err());
        fs::write(&release, b"release").unwrap();
        assert!(child.wait().unwrap().success());
        assert!(document_lock(&dir, 2, 7).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lock_child_process_holds_document_lock() {
        let Ok(dir) = std::env::var("YUQUE_LOCK_TEST_DIR") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let _lock = document_lock(&dir, 2, 7).unwrap();
        fs::write(dir.join("ready"), b"ready").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !dir.join("release").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            dir.join("release").exists(),
            "parent did not release lock test"
        );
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
