# AgentIR MCP server — client configuration

`agentir-mcp` exposes the compiler over MCP stdio transport
(`python/agentir/mcp_server.py`, FastMCP). Tools wrap the same code
paths as the CLI and Python API — nothing is simulated.

## Install

```bash
pip install 'agentir[mcp]'   # published wheel
# from source:
maturin build --release && pip install target/wheels/agentir-*.whl 'mcp>=1.8,<2'
```

Requires the `agentir` native module (abi3 wheel, Python >=3.10).
Vocab-bound tools additionally take a HuggingFace `tokenizer.json`
path per call — the server holds no tokenizer state.

## Tools

| tool | wraps | notes |
|---|---|---|
| `agentir_validate_schema` | `agentir compile --check` | schema → diagnostics, no artifact written |
| `agentir_compile_schema` | `agentir compile` | schema → `.air` bytes (temp file) + summary |
| `agentir_inspect_artifact` | `agentir inspect` | `.air` path → IR tree + meta |
| `agentir_mask_preview` | `MaskSession` | schema + tokenizer.json → live mask sample |

## One-command client setup

```bash
agentir-mcp install --client claude   # Claude Desktop
agentir-mcp install --client cursor   # global ~/.cursor/mcp.json
```

`install` resolves the absolute `agentir-mcp` entry-point path (desktop
clients start with a bare `PATH`), merges the `agentir` entry into
`mcpServers` preserving every other configured server, and is
idempotent — a second run reports "already configured". `--dry-run`
prints the merged config without writing. Config paths:
`~/Library/Application Support/Claude/claude_desktop_config.json`
(macOS), `%APPDATA%\Claude\claude_desktop_config.json` (Windows),
`~/.config/Claude/claude_desktop_config.json` (Linux); Cursor:
`~/.cursor/mcp.json`. Restart the client after installing.

## Manual config (if not using `install`)

```json
{
  "mcpServers": {
    "agentir": {
      "command": "agentir-mcp"
    }
  }
}
```

For Cursor, enable under Settings → MCP.

## Generic MCP client

Any stdio client can launch it directly:

```json
{ "command": "agentir-mcp", "args": [], "transport": "stdio" }
```

Or spawn manually for a smoke test:

```bash
printf '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}\n' | agentir-mcp
```

## Verification status (honest)

- **Verified:** server responds over real stdio JSON-RPC —
  `tools/list` returns the 4 tools above (`initialize` +
  `tools/list` handshake exercised end-to-end, 2026-12).
- **Verified:** all 4 tools driven end-to-end by the **official MCP
  Inspector CLI** (`@modelcontextprotocol/inspector --cli`, the
  reference client implementation): schema validation both ways,
  dialect-error propagation, compile→inspect artifact roundtrip, and
  the vocab-bound mask preview at 151k (2026-12-17). Re-run:
  `PYTHON=<py> TOKENIZER=<tokenizer.json> bash scripts/mcp_inspector.sh`.
- **Verified:** SDK-level protocol loop —
  `scripts/mcp_e2e.py` (official `mcp` Python client, wired into CI).
- **Verified:** `agentir-mcp install --client cursor --dry-run` merges
  into a real populated `~/.cursor/mcp.json` preserving existing
  servers (2026-12-23); merge/preserve/idempotency covered by
  `test_mcp_server.py::TestMcpInstall`.
- **Not yet verified:** Claude Desktop / Cursor in-client runs —
  that check exercises the client's own stdio launch, not our code.
  The emitted config shapes are the standard ones for those clients;
  until an in-client run lands, treat as expected-to-work, not proven.
