# Architecture

One core, two entry points, one contract, synchronized evolution, minimal maintenance cost.

- One Cargo package, one library and one executable (`yuque`).
- `src/core`: shared request types, business operations, document rules and results.
- `src/adapters`: CLI and MCP protocol parsing, formatting and write authorization. Neither adapter calls the other; the executable selects an entry point.
- `src/infra`: HTTPS transport, OS credential storage, bounded file input and verified backup persistence.
- `tests`: CLI and MCP integration tests; business tests remain beside their implementation.

Dependencies should point inward; prefer existing concrete implementations and introduce ports only where a real boundary or a test requires one. Do not duplicate business logic, introduce generic command buses, or expose local credentials or arbitrary file paths to MCP. Preserve the existing UpdateIo fault-injection boundary. Shared input and output contracts must evolve together; all mutations retain explicit authorization, revision checks, backups and no automatic retry on an uncertain result.

The composition root assembles the same Core context for both adapters. The core owns three external ports (transport, credentials and storage); concrete implementations depend on those ports. The existing io::Error mappings still need a unified business error contract. Treat that as follow-up work, not as a reason to add speculative abstractions. Existing command syntax and public tool names are compatibility contracts.
