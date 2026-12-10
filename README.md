# yuque-rs

Experimental Rust CLI for authorized access to your own Yuque account without an OpenAPI token.

## P1 preview

Sign in to Yuque yourself. Supply your own Cookie request header at the hidden terminal prompt. Do not pass it on the command line, share it, or commit it.

```sh
cargo run --locked -p yuque-cli -- doctor
cargo run --locked -p yuque-cli -- auth login
cargo run --locked -p yuque-cli -- auth status --json
cargo run --locked -p yuque-cli -- auth logout
```

The CLI verifies identity with a read-only HTTPS request to /api/mine, disables redirects and automatic proxy discovery, and stores verified credentials in the OS credential store (Windows Credential Manager, macOS Keychain, Linux Secret Service). Linux needs an available, unlocked Secret Service. There is no plaintext fallback. Logout removes the local credential; it does not revoke the server-side session. Sign out on Yuque itself to invalidate the session where supported.

Exit codes: 0 authenticated/success, 1 indeterminate/error, 2 invalid arguments, 3 unauthenticated. The non-public endpoint and response schema still need real-account validation.

## Development

Use the committed Cargo.lock and run cargo fmt, Clippy and workspace tests. Preview binaries are intended for Linux x64, Windows x64 and macOS ARM64 via PR CI. No official release or document writes yet.

License selection pending maintainer decision.
