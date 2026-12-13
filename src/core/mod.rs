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
