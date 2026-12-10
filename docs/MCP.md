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

## Claude Desktop

`~/Library/Application Support/Claude/claude_desktop_config.json`
(macOS) / `%APPDATA%\Claude\claude_desktop_config.json` (Windows):

```json
{
  "mcpServers": {
    "agentir": {
      "command": "agentir-mcp"
    }
  }
}
```

If `agentir-mcp` is not on Claude's `PATH` (launched outside a shell),
use the absolute path — e.g.
`"command": "/Users/you/.local/bin/agentir-mcp"` or the venv's
`bin/agentir-mcp`. Restart Claude Desktop after editing.

## Cursor

Project-scoped `.cursor/mcp.json` or global `~/.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "agentir": {
      "command": "agentir-mcp"
    }
  }
}
```

Enable under Settings → MCP. Same `PATH` caveat applies.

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
- **Not yet verified:** Claude Desktop / Cursor in-client runs. The
  config shapes above are the standard ones for those clients; first
  in-client verification updates this section and moat-F's register
  evidence. Until then treat them as expected-to-work, not proven.
