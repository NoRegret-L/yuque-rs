//! Stable CLI wire types. No business logic, IO implementation, or credentials.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_INPUT_BYTES: u64 = 32 * 1024 * 1024;
pub const INPUT_TOO_LARGE: &str = "Machine request exceeds size limit";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    #[default]
    Related,
    Public,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub book_id: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub book_id: u64,
    pub doc_id: u64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListDocuments {
    pub book_id: u64,
    #[serde(default)]
    pub check_catalog: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetDocument {
    pub book_id: u64,
    pub doc_id: u64,
    /// Return Markdown instead of native content.
    #[serde(default)]
    pub markdown: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub query: String,
    #[serde(default)]
    pub scope: SearchScope,
    pub page: Option<u64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create {
    pub book_id: u64,
    pub title: String,
    pub markdown: String,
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
    pub operations: Vec<Operation>,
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

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    Id { id: String },
    Path { path: Vec<usize>, sha256: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Replace { target: Target, fragment: String },
    InsertBefore { target: Target, fragment: String },
    Delete { target: Target },
    MoveBefore { source: Target, target: Target },
}

/// One semantic request on stdin. Writes additionally require CLI --apply.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "operation",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Call {
    GetUser,
    AuthStatus,
    ListBooks,
    GetBook(Book),
    GetToc(Book),
    ListDocuments(ListDocuments),
    SearchDocuments(Search),
    GetDocument(GetDocument),
    PrepareDocument(Document),
    CreateDocument(Create),
    EditDocument(EditRequest),
    RestoreDocument(RestoreRequest),
}

impl Call {
    pub fn is_write(&self) -> bool {
        matches!(
            self,
            Self::CreateDocument(_) | Self::EditDocument(_) | Self::RestoreDocument(_)
        )
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Success { data: Value },
    Rejected { message: String },
    Failed { message: String },
    Uncertain { message: String },
}

impl Response {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Success { .. } => 0,
            Self::Rejected { .. } => 2,
            Self::Failed { .. } | Self::Uncertain { .. } => 1,
        }
    }
}
