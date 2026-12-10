# yuque-rs

Rust CLI-first foundation for Yuque. Goal: access your own Yuque documents using an authorized browser session without an OpenAPI token.

**P0 only:** offline CLI, shared core, tests, CI and tag-triggered release pipeline. No login, document access, MCP server or session storage is implemented yet.

## Run

Requires Rust 1.85 or later.

```sh
cargo run --locked -p yuque-cli -- --help
cargo run --locked -p yuque-cli -- status
cargo test --workspace --locked
```

## Architecture

- yuque-core: shared domain logic.
- yuque-cli: executable named yuque; CLI-first adapter.
- Future authentication and MCP adapters will reuse the core; no placeholder crates or dependencies.

P0 has no third-party Rust dependencies. Evaluate clap when nested commands arrive; evaluate reqwest, keyring, browser automation and rmcp only when their functionality is implemented. Do not commit browser credentials or session data.

## CI and release

CI uses Linux for formatting, Clippy and tests, with Cargo caching and cancellation of superseded runs. Cross-platform release compilation is reserved for version tags. Update the workspace version and lockfile together before tagging. Release builds check that the binary version matches the tag and publish archives with SHA256 checksums. No release tag is created by initialization.

## Next

P1: verify authorized browser login and session storage before adding document operations. Default to read-only access. Non-public Yuque interfaces may change.

License selection pending maintainer decision.
