# yuque-rs

Experimental Rust CLI for authorized access to your own Yuque account without an OpenAPI token.

## Windows installation (Scoop)

Install the published Windows x64 preview using Scoop:

```powershell
scoop bucket add yuque-rs https://github.com/NoRegret-L/yuque-rs
scoop install yuque-rs/yuque
scoop update yuque
```

Windows x64 only for now. The release workflow builds once, packages a ZIP containing yuque.exe, computes SHA256, publishes the manifest and updates the bucket. No installation scripts or credential migration are needed. Windows preview installation and upgrades have been validated; stable release automation still needs validation.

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
yuque doc list <book-id> --check --json
yuque doc get <book-id> <doc-id> --markdown --json
```

These commands return only selected identity/book metadata as JSON on stdout. Errors go to stderr; exit 3 means missing or rejected credentials. Book listing represents the response of the personal-books endpoint, not a guarantee of exhaustive team or paginated results. Windows real-account validation of user and personal book listing succeeded (41 books returned). Book get selects metadata from the personal listing, not an independent detail endpoint. The unsupported namespace field has been removed. Windows real-account tests also verified book metadata, TOC, document listing and Lake content reading. Search defaults to related; use --scope public for public documents; unfiltered search is unsupported. Supply scope only through the flag, not raw is:related/is:public terms. Related cannot be combined with url: because upstream ignores the URL filter. Search returns one upstream page; total remains null when unavailable. The scope field describes the requested scope, not independently verified access permissions. doc list returns only the upstream response, with total when provided, and does not claim complete pagination. Optional doc list --check compares listed IDs with the catalog and reports missing IDs and duplicates; it does not prove that off-catalog documents are complete or fetch extra pages. Optional doc get --markdown requests upstream mode=markdown and maps the documented sourcecode string to body with body_format=markdown; format remains the original document format. Missing sourcecode is an error, not a silent raw-content fallback. Windows real-account validation confirmed Markdown retrieval; conversion fidelity for special cards is not guaranteed. HTTP JSON responses are limited to 32 MiB (explicit memory budget); oversized responses fail without returning truncated data.

Web API references: [yuque-cookie-plugin](https://github.com/c-sunc6/yuque-cookie-plugin), [yuque-cli](https://pypi.org/project/yuque-cli/0.1.0/). Additional Web API route reference: [yuque-ai-mcp](https://github.com/yehuoshun/yuque-ai-mcp/tree/main/server/src/web-doc). MCP wraps CLI commands, not the HTTP layer.

## P3.1 experimental creation

```sh
yuque doc create <book-id> --title "Example" --file example.md --json
```

Explicitly creates a new Markdown document with public=0 and requests catalog append. The book's own visibility policy still applies. Supply UTF-8 Markdown from a regular local file (32 MiB input budget). The stored Cookie must contain exactly one yuque_ctoken. The CLI sends one POST, then reads native Markdown to check title and parsed Markdown event equivalence (CommonMark plus tables, strikethrough, task lists and math; no general guarantee for proprietary cards). If the outcome is uncertain or readback fails, inspect the book before retrying; creation is not idempotent. No automatic rollback, overwrite, or delete. Real-account creation and catalog attachment succeeded; semantic readback verification and negative verification succeeded. Use `yuque doc verify <book-id> <doc-id> --title Example --file example.md --json` to verify an existing document without writing. Reference: [createMarkdownDoc](https://github.com/c-sunc6/yuque-cookie-plugin/blob/main/src/client-cookie.ts).

## P3.2 experimental backup

```sh
yuque doc backup <book-id> <doc-id> --out snapshot.json --json
```

Read-only backup captures published content and edit-mode draft fields with draft_version. Known fields only; no raw response or session headers. The output file must not exist. The CLI creates it exclusively, syncs and compares the bytes read back through the same file handle. Use a private local directory: Windows inherits directory ACLs, Unix requests mode 0600. The snapshot contains private document content; it is not encrypted. On local write failure a partial file may remain; never treat it as verified. Published and edit reads are sequential, not an atomic server snapshot. Attachments, arbitrary serializer metadata, restoration and concurrent editing safety are not guaranteed. Real-account backup and no-overwrite validation succeeded.

## P3.3 experimental Lake replacement

```sh
yuque doc update <book-id> <doc-id> --lake replacement.lake --backup new-snapshot.json --json
yuque doc update <book-id> <doc-id> --lake replacement.lake --backup new-snapshot.json --apply --json
```

Default is read-only preflight. Explicit --apply requires a new backup, checks the snapshot again, saves a native Lake draft with draft_version, verifies draft bytes and publishes, then checks published bytes. Rejects divergent drafts, non-Lake documents and unchanged content. No Markdown replacement, automatic rollback or retry. The Lake prefix is only a format guard, not full schema validation. Real-account Lake save, publish, backup and Markdown readback succeeded on Windows x64. Server enforcement of revision conflicts and publication races remain unverified. The CLI also compares published and edit content before saving and checks the snapshot again before publishing. Automatic HTTP retries are disabled. Use only disposable documents without concurrent editors. Errors after saving may leave an unpublished draft; inspect before retrying. Reference: [applyLakeDoc](https://github.com/c-sunc6/yuque-cookie-plugin/blob/main/src/client-cookie.ts).

## P3 safety acceptance and P4 boundary

Windows CI covers existing backup preservation, local Lake input rejection, uncertain publish readback, and ordered update execution with injected failures and conflicts. The scripted transaction tests establish client-side sequencing, not server atomicity.

For automation, successful JSON is written to stdout; errors are written to stderr with a nonzero exit status. A write-related error does not establish that no remote mutation occurred. Inspect the document and backup before any retry. P4 targets full document editing through an embedded Rust MCP server; no separate MCP binary or updater. Do not pass cookies to MCP or expose credentials in tool results.

## P4 embedded MCP (development)

`yuque mcp` starts a local stdio server in the same executable, using the official Rust rmcp SDK. It dispatches argument arrays to the current executable without a shell. Protocol stdout is isolated from CLI output.

Read tools support existing JSON queries and `doc prepare <book> <doc> --json`, which returns checked native Lake bytes, document identity, draft version and SHA256. The write route is explicitly enabled by `yuque mcp --allow-write`; configure the client to request human approval for every write. The flag is a local opt-in, not proof of per-call approval. The write route supports Markdown creation and bound Lake batches through bounded stdin, not arbitrary filesystem paths. `doc prepare` includes node paths, IDs, hashes and byte ranges when the XML-compatible subset parses; otherwise nodes is null. `doc edit BOOK DOC --stdin --apply --json` accepts a JSON object with book_id, doc_id, draft_version, body_sha256 and operations. Operations are replace, insert_before, delete and move_before; targets are {id} or {path,sha256}. Only supported plain top-level blocks can be changed. Backups and document locks are stored in `.yuque-rs` under LOCALAPPDATA on Windows or HOME on Unix. Windows permissions inherit the user directory ACL; Unix requires private directory permissions. Both CLI apply and MCP edit acquire the same per-document OS lock. Restore is available only through the local CLI: first run `doc prepare`, then `doc restore BOOK DOC --from BACKUP --expect-version N --expect-sha256 HASH --apply --json`. It checks the current revision, validates the backup identity and Lake consistency, writes a fresh pre-restore backup, and reuses the normal verified update transaction. Restore is deliberately not exposed over MCP because it accepts a filesystem path. Remote atomicity remains unverified; use disposable documents without concurrent editors. Never automatically retry uncertain writes.

Example client configuration (manual):

```json
{"mcpServers":{"yuque":{"command":"yuque","args":["mcp","--allow-write"]}}}
```

Architecture reference: [OfficeCLI McpServer.cs](https://github.com/iOfficeAI/OfficeCLI/blob/main/src/officecli/McpServer.cs).

## Automated previews

Pushes to the maintainer's preview/* branches run Windows CI and publish the exact tested executable to a GitHub prerelease and the main Scoop bucket automatically. Preview versions use the workspace version and CI run number (numbers may skip). Other PRs do not publish; stable releases retain their explicit tag workflow. A failed check prevents publishing, and a newer or stable bucket version cannot be downgraded by a preview. Publication uses a separate lightweight job and no second Rust build.

## Development

Use the committed Cargo.lock and run cargo fmt --all, Clippy and workspace tests. Before pushing, run cargo fmt --all -- --check. Current CI and binary distribution target Windows x64 only. macOS and Linux builds and native credential-store validation are paused; portable source code is retained. In PowerShell, invoke a downloaded executable as `.\yuque.exe` unless it is on PATH. No stable release yet; document updates are experimental.

License selection pending maintainer decision.
