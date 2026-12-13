//! Shared Yuque session and document operations.
pub mod auth;
pub mod backup;
pub(crate) mod input;
pub mod lake;
pub(crate) mod ports;
pub mod read;
pub mod update;
pub mod write;

pub use ports::Core;

// Public business capabilities. Local credential and filesystem operations are intentionally excluded.
pub const PUBLIC_TOOLS: &[(&str, &str)] = &[
    ("yuque_get_user", "user me --json"),
    ("yuque_auth_status", "auth status --json"),
    ("yuque_list_books", "book list --json"),
    ("yuque_get_book", "book get"),
    ("yuque_get_toc", "book toc"),
    ("yuque_list_documents", "doc list"),
    ("yuque_search_documents", "search"),
    ("yuque_get_document", "doc get"),
    ("yuque_prepare_document", "doc prepare"),
    ("yuque_create_document", "doc create"),
    ("yuque_edit_document", "doc edit"),
    ("yuque_restore_document", "doc restore"),
];
