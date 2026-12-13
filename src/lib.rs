//! Yuque business operations shared by CLI and MCP.
pub mod core;
mod infra;

/// Assemble the same business core for either entry point.
pub fn service() -> core::Core<'static> {
    infra::service()
}
