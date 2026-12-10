# yuque-rs

Experimental Rust CLI for authorized access to your own Yuque account without an OpenAPI token.

## P1 preview

Install Chrome or Chromium. Rustup selects the pinned development toolchain.

```sh
cargo run --locked -p yuque-cli -- doctor
cargo run --locked -p yuque-cli -- auth login
cargo run --locked -p yuque-cli -- auth status --json
cargo run --locked -p yuque-cli -- auth logout
```

Sign in manually and press Enter in the terminal. Authentication is probed using a same-origin read-only request to /api/mine, with only a session-state code returned to Rust. No raw cookies are exported. A 401 is unauthenticated; malformed responses, redirects and transport failures are indeterminate. The non-public endpoint and response schema require real-account validation.

A dedicated per-user browser profile retains the browser session. Do not share or back up this directory to public or cloud repositories. On Unix the directory must be private (0700); on Windows it relies on the user profile's ACL. An OS file lock serializes cooperating yuque-rs processes. Do not launch another browser using this profile. Logout opens the dedicated browser for normal website sign-out and succeeds only after an explicit unauthenticated result. It does not delete the profile. The identity schema is experimental; unfamiliar responses fail closed.

Exit codes: 0 authenticated/success, 1 indeterminate/error, 2 invalid arguments, 3 unauthenticated (status/login); logout returns 0 only for unauthenticated.

## Development

Core and CLI share one Cargo workspace. CI runs offline tests, formatting and Clippy, with dependency caching restored for P1. CI uses the committed Cargo.lock and strict formatting. Browser automation defaults are disabled to retain normal browser credential protection and phishing defenses. No P1 release yet. No document writes or MCP adapter are implemented.

License selection pending maintainer decision.

## Preview validation

PR CI runs the production JavaScript probe against loopback HTTP fixtures (Node is a test-only dependency supplied by the runner), then builds debug preview binaries for Linux x64, Windows x64 and macOS ARM64 after the Linux quality gate. The preview jobs also exercise native file locking. Download the matching artifact from the successful PR workflow run. No official release is published. Real Yuque identity response and browser login remain unverified.
