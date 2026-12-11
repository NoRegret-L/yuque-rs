# yuque-rs

Experimental Rust CLI for authorized access to your own Yuque account without an OpenAPI token.

## Windows installation (Scoop)

Install the published Windows x64 preview using Scoop:

```powershell
scoop bucket add yuque-rs https://github.com/NoRegret-L/yuque-rs
scoop install yuque-rs/yuque
scoop update yuque
```

Windows x64 only for now. The release workflow builds once, packages a ZIP containing yuque.exe, computes SHA256, publishes the manifest and updates the bucket. No installation scripts or credential migration are needed. The first preview was installed successfully via Scoop; preview.2 upgrade succeeded; stable release automation still needs validation.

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
yuque search "keyword" --json
yuque search "keyword" --page 2 --json
yuque search "keyword" --scope public --json
yuque search "keyword" --scope all --json
yuque doc list <book-id> --check --json
yuque doc get <book-id> <doc-id> --markdown --json
```

These commands return only selected identity/book metadata as JSON on stdout. Errors go to stderr; exit 3 means missing or rejected credentials. Book listing represents the response of the personal-books endpoint, not a guarantee of exhaustive team or paginated results. Windows real-account validation of user and personal book listing succeeded (41 books returned). Book get selects metadata from the personal listing, not an independent detail endpoint. The unsupported namespace field has been removed. Windows real-account tests also verified book metadata, TOC, document listing and Lake content reading. Search defaults to related; use --scope public or all to change visibility. Supply scope only through the flag, not raw is:related/is:public terms. Related cannot be combined with url: because upstream ignores the URL filter. Search returns one upstream page; total remains null when unavailable. The scope field describes the requested scope, not independently verified access permissions. doc list returns only the upstream response, with total when provided, and does not claim complete pagination. Optional doc list --check compares listed IDs with the catalog and reports missing IDs and duplicates; it does not prove that off-catalog documents are complete or fetch extra pages. Optional doc get --markdown requests upstream mode=markdown and maps the documented sourcecode string to body with body_format=markdown; format remains the original document format. Missing sourcecode is an error, not a silent raw-content fallback. Real-account validation remains pending. HTTP JSON responses are limited to 32 MiB (explicit memory budget); oversized responses fail without returning truncated data.

Web API references: [yuque-cookie-plugin](https://github.com/c-sunc6/yuque-cookie-plugin), [yuque-cli](https://pypi.org/project/yuque-cli/0.1.0/). Additional Web API route reference: [yuque-ai-mcp](https://github.com/yehuoshun/yuque-ai-mcp/tree/main/server/src/web-doc). MCP will wrap CLI commands, not duplicate the HTTP layer.

## Safe diagnostics

```sh
yuque diagnose search "keyword" --scope all --json
yuque diagnose markdown <book-id> <doc-id> --json
```

Diagnostics issue the same read-only request as the corresponding command and return HTTP status, known field types and lengths, and projection status. They never return arbitrary response keys, raw values, document text, search terms or credentials. A successful diagnostic command is not proof that the underlying operation succeeded; inspect http_status and projection_ok. Markdown mode now also requests merge_dynamic_data=false and X-Requested-With as supported by the referenced Cookie client. Search diagnostics include numeric num_hits and error_hits; normal search also reports error_hits when supplied. Unfiltered search retains its original wire parameters; a zero result is not silently replaced or merged with another scope.

## Automated previews

Pushes to the maintainer's feat/p2-read-api or preview/* branches run Windows CI and publish the exact tested executable to a GitHub prerelease and the main Scoop bucket automatically. Preview versions use the workspace version and CI run number (numbers may skip). Other PRs do not publish; stable releases retain their explicit tag workflow. A failed check prevents publishing, and a newer or stable bucket version cannot be downgraded by a preview. Publication uses a separate lightweight job and no second Rust build.

## Development

Use the committed Cargo.lock and run cargo fmt, Clippy and workspace tests. Current CI and binary distribution target Windows x64 only. macOS and Linux builds and native credential-store validation are paused; portable source code is retained. In PowerShell, invoke a downloaded executable as `.\yuque.exe` unless it is on PATH. No stable release or document writes yet.

License selection pending maintainer decision.
