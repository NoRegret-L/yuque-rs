# yuque-rs

Experimental Rust CLI for authorized access to your own Yuque account without an OpenAPI token.

## Windows installation (Scoop)

After the first stable tagged release publishes its manifest to the repository:

```powershell
scoop bucket add yuque-rs https://github.com/NoRegret-L/yuque-rs
scoop install yuque-rs/yuque
scoop update yuque
```

Windows x64 only for now. The release workflow builds once, packages a ZIP containing yuque.exe, computes SHA256, publishes the manifest and updates the bucket. No installation scripts or credential migration are needed. Until a release exists, use CI preview artifacts.

## P1 preview

Sign in to Yuque yourself. Supply your own Cookie request header at the hidden terminal prompt. Do not pass it on the command line, share it, or commit it.

```sh
cargo run --locked -p yuque-cli -- doctor
cargo run --locked -p yuque-cli -- auth login
cargo run --locked -p yuque-cli -- auth status --json
cargo run --locked -p yuque-cli -- auth logout
```

The CLI verifies identity with a read-only HTTPS request to /api/mine, disables redirects and automatic proxy discovery, and stores verified credentials in the OS credential store (Windows Credential Manager, macOS Keychain, Linux Secret Service). Linux needs an available, unlocked Secret Service. There is no plaintext fallback. Logout removes the local credential; it does not revoke the server-side session. Sign out on Yuque itself to invalidate the session where supported.

Exit codes: 0 authenticated/success, 1 indeterminate/error, 2 invalid arguments, 3 unauthenticated. The non-public endpoint and response schema were validated on Windows x64 with a real account on 2026-12-10. They may change without notice. Native credential-store and real-account smoke tests on macOS and Linux remain pending.

## P2 read-only CLI (experimental)

After login:

```sh
yuque user me --json
yuque book list --json
yuque book get <book-id> --json
yuque book toc <book-id> --json
yuque doc list <book-id> --json
yuque doc get <book-id> <doc-id> --json
```

These commands return only selected identity/book metadata as JSON on stdout. Errors go to stderr; exit 3 means missing or rejected credentials. Book listing represents the response of the personal-books endpoint, not a guarantee of exhaustive team or paginated results. Windows real-account validation of user and personal book listing succeeded (41 books returned). Book get selects metadata from the personal listing, not an independent detail endpoint. The unsupported namespace field has been removed. New TOC/document commands are experimental; doc list returns only the upstream response, with total when provided, and does not claim complete pagination. Document bodies retain original fields and formats.

Web API references: [yuque-cookie-plugin](https://github.com/c-sunc6/yuque-cookie-plugin), [yuque-cli](https://pypi.org/project/yuque-cli/0.1.0/). Additional Web API route reference: [yuque-ai-mcp](https://github.com/yehuoshun/yuque-ai-mcp/tree/main/server/src/web-doc). MCP will wrap CLI commands, not duplicate the HTTP layer.

## Development

Use the committed Cargo.lock and run cargo fmt, Clippy and workspace tests. Preview binaries for Linux x64, Windows x64 and macOS ARM64 have passed PR CI. In PowerShell, invoke a downloaded executable as `.\yuque.exe` unless it is on PATH. No official release or document writes yet.

License selection pending maintainer decision.
