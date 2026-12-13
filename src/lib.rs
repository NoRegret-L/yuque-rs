//! Yuque business operations used by the CLI.
pub mod contract;
pub mod core;
mod infra;

/// Assemble the business core for CLI operations.
pub fn service() -> core::Core<'static> {
    infra::service()
}
