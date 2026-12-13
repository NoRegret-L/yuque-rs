# Architecture

CLI-first / CLI-as-API: one core, one CLI contract, multiple consumers, minimal maintenance.

- One Cargo package, one executable (`yuque`). CLI is the only public business execution interface.
- `src/contract.rs`: serializable request types, response envelope, write classification, generated schema. No IO implementations or business logic.
- `src/adapters/cli.rs`: existing interactive and script commands. `machine.rs`: JSON stdin dispatch to the same core.
- `src/adapters/mcp.rs`: semantic MCP tools; calls the installed executable using a fixed argument vector and JSON stdin. Never imports core or infrastructure.
- `src/core`: business rules and the three real external ports. `src/infra`: their implementations.

Current consumers: MCP only. Do not build GUI, HTTP servers, SDKs or speculative extension frameworks.

## Machine contract

`yuque call --stdin --json` reads exactly one request, e.g. `{"operation":"get_book","arguments":{"book_id":123}}`. Add `--apply` before `--json` for writes. `yuque schema --json` emits the request JSON Schema from the same Rust types used by MCP. Machine requests are UTF-8 JSON, bounded to the existing 32 MiB input budget, including envelope overhead.

Stdout contains one response: `{"state":"success","data":...}` (exit 0), `{"state":"rejected","message":"..."}` (exit 2), or `{"state":"failed"|"uncertain","message":"..."}` (exit 1). Auth status success means the check completed; inspect its data state. Existing individual CLI command syntax, output and exit codes remain compatible.

MCP preserves tool names and schema, checks --allow-write before launching any write, and passes --apply only for a permitted write. Per-write human approval is the client's responsibility. No shell, credentials in arguments, arbitrary commands or paths from MCP. No automatic retries. Missing or inconsistent CLI response is uncertain for writes. Existing locks, backup, revision and readback checks remain in the core. The unresolved divergent-draft recovery gap and remote publish races are not solved by this migration.

Preserve the existing UpdateIo fault-injection boundary. New public capabilities first land in CLI, then MCP as needed. Keep CI fast and remove obsolete paths.

The integration tests compare the generated CLI operation schema with MCP tool names and assert identical structured rejection results across every parameterized tool. Oversized machine requests are rejected using the shared input budget before MCP starts a child; incomplete pipe writes or mismatched exit statuses cannot be accepted as verified results.
