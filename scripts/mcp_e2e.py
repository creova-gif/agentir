#!/usr/bin/env python3
"""MCP server end-to-end verification: real stdio JSON-RPC handshake.

Spawns ``python/agentir/mcp_server.py`` and drives the MCP protocol —
``initialize`` → ``notifications/initialized`` → ``tools/list`` →
``tools/call`` — asserting the server answers with live compiler
results, not canned responses.

Requires a Python with ``agentir`` (native module) and ``mcp`` installed::

    pip install -e '.[mcp]'   # or: maturin build && pip install target/wheels/…
    python3 scripts/mcp_e2e.py [python-interpreter]

Exit 0 = server verified; non-zero = handshake/tool failure.
"""

from __future__ import annotations

import json
import queue
import subprocess
import sys
import threading
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SERVER = REPO / "python" / "agentir" / "mcp_server.py"

EXPECTED_TOOLS = {
    "agentir_validate_schema",
    "agentir_compile_schema",
    "agentir_inspect_artifact",
    "agentir_mask_preview",
}


def main() -> int:
    interp = sys.argv[1] if len(sys.argv) > 1 else sys.executable
    proc = subprocess.Popen(
        [interp, str(SERVER)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        cwd=REPO,
    )
    lines: queue.Queue[str] = queue.Queue()

    def reader() -> None:
        assert proc.stdout is not None
        for line in proc.stdout:
            lines.put(line.strip())

    threading.Thread(target=reader, daemon=True).start()

    def call(msg: dict) -> None:
        assert proc.stdin is not None
        proc.stdin.write(json.dumps(msg) + "\n")
        proc.stdin.flush()

    def recv(msg_id: int, timeout: float = 15.0) -> dict:
        while True:
            line = lines.get(timeout=timeout)
            r = json.loads(line)
            if r.get("id") == msg_id:
                return r

    ok = True

    call(
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "agentir-mcp-e2e", "version": "0.1"},
            },
        }
    )
    r = recv(1)
    caps = r.get("result", {}).get("capabilities", {})
    print(f"initialize: protocol={r.get('result', {}).get('protocolVersion')} caps={list(caps)}")
    ok &= "tools" in caps

    call({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    call({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
    r = recv(2)
    tools = {t["name"] for t in r["result"]["tools"]}
    missing = EXPECTED_TOOLS - tools
    print(f"tools/list: {sorted(tools)}")
    if missing:
        print(f"MISSING tools: {missing}")
        ok = False

    call(
        {
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "agentir_validate_schema",
                "arguments": {
                    "schema_json": '{"type":"object","properties":{"a":{"type":"integer"}}}'
                },
            },
        }
    )
    r = recv(3)
    payload = r["result"]["content"][0]["text"]
    print(f"validate(valid schema): {payload.strip()}")
    ok &= '"valid": true' in payload

    call(
        {
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "agentir_validate_schema",
                "arguments": {"schema_json": '{"type":"unknown_kind"}'},
            },
        }
    )
    r = recv(4)
    payload = r["result"]["content"][0]["text"]
    print(f"validate(invalid schema): {payload.strip()}")
    ok &= '"valid": false' in payload and "unknown_kind" in payload

    proc.terminate()
    proc.wait(timeout=5)
    print(f"server exit: rc={proc.returncode}")

    if ok:
        print("MCP e2e: PASS")
        return 0
    print("MCP e2e: FAIL")
    return 1


if __name__ == "__main__":
    sys.exit(main())
