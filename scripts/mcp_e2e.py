#!/usr/bin/env python3
"""MCP server end-to-end verification via the official MCP Python SDK.

Spawns ``python/agentir/mcp_server.py`` over stdio and drives the real
client stack — ``mcp.client.stdio.stdio_client`` + ``ClientSession`` —
the same code path Claude Desktop / Cursor / any MCP host uses:
``initialize`` handshake → ``tools/list`` → ``tools/call``, asserting
the server answers with live compiler results, not canned responses.

Requires a Python with ``agentir`` (native module) and ``mcp`` installed::

    pip install -e '.[mcp]'   # or: maturin build && pip install target/wheels/…
    python3 scripts/mcp_e2e.py

Exit 0 = server verified; non-zero = handshake/tool failure.
"""

from __future__ import annotations

import asyncio
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SERVER = REPO / "python" / "agentir" / "mcp_server.py"

EXPECTED_TOOLS = {
    "agentir_validate_schema",
    "agentir_compile_schema",
    "agentir_inspect_artifact",
    "agentir_mask_preview",
}


async def run() -> bool:
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    params = StdioServerParameters(
        command=sys.executable, args=[str(SERVER)], cwd=str(REPO)
    )
    ok = True
    async with (
        stdio_client(params) as (read, write),
        ClientSession(read, write) as session,
    ):
        init = await session.initialize()
        caps = init.capabilities
        print(
            f"initialize: protocol={init.protocolVersion} "
            f"server={init.serverInfo.name} tools_cap={caps.tools is not None}"
        )
        ok &= caps.tools is not None

        tools = {t.name for t in (await session.list_tools()).tools}
        print(f"tools/list: {sorted(tools)}")
        missing = EXPECTED_TOOLS - tools
        if missing:
            print(f"MISSING tools: {missing}")
            ok = False

        r = await session.call_tool(
            "agentir_validate_schema",
            {"schema_json": '{"type":"object","properties":{"a":{"type":"integer"}}}'},
        )
        text = r.content[0].text  # type: ignore[union-attr]
        print(f"validate(valid schema): {text.strip()}")
        ok &= '"valid": true' in text

        r = await session.call_tool(
            "agentir_validate_schema",
            {"schema_json": '{"type":"unknown_kind"}'},
        )
        text = r.content[0].text  # type: ignore[union-attr]
        print(f"validate(invalid schema): {text.strip()}")
        ok &= '"valid": false' in text and "unknown_kind" in text
    return ok


def main() -> int:
    try:
        ok = asyncio.run(run())
    except ImportError as e:
        print(f"mcp SDK missing: {e}", file=sys.stderr)
        return 2
    except BaseException as e:  # noqa: BLE001 — report any handshake/tool failure
        print(f"MCP e2e: FAIL ({type(e).__name__}: {e})", file=sys.stderr)
        return 1
    if ok:
        print("MCP e2e: PASS")
        return 0
    print("MCP e2e: FAIL")
    return 1


if __name__ == "__main__":
    sys.exit(main())
