//! Shared domain logic for the CLI and future MCP adapter.

/// The only currently available capability is the offline engineering foundation.
pub const fn stage() -> &'static str {
    "P0: offline foundation; Yuque authentication and document access not implemented"
}

#[cfg(test)]
mod tests {
    #[test]
    fn stage_does_not_claim_connectivity() {
        assert!(super::stage().contains("not implemented"));
    }
}
