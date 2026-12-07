"""AgentIR MCP server — exposes the compiler to MCP-enabled agents.

Run: ``agentir-mcp`` (stdio transport, the MCP default).

Tools wrap the same code paths as the CLI/Python API — nothing here is
a simulation. Requires the ``agentir`` native module and, for
vocab-bound tools, a HuggingFace ``tokenizer.json`` path.
"""

from __future__ import annotations

import json
import tempfile
from pathlib import Path
from typing import Any

from mcp.server.fastmcp import FastMCP

import agentir

mcp = FastMCP("agentir")


def _ir_summary(node: Any, depth: int = 0) -> list[str]:
    """Render the .air IR JSON into indented lines (mirrors `agentir inspect`)."""
    pad = "  " * depth
    if not isinstance(node, dict):
        return [f"{pad}?"]
    kind = node.get("kind", "?")
    lines: list[str] = []
    if kind == "object":
        fields = node.get("fields", [])
        lines.append(f"{pad}object ({len(fields)} fields)")
        for f in fields:
            req = "required" if f.get("required") else "optional"
            lines.append(f"{pad}  .{f.get('name')} ({req})")
            lines.extend(_ir_summary(f.get("ty"), depth + 2))
    elif kind == "array":
        lines.append(f"{pad}array")
        lines.extend(_ir_summary(node.get("elem"), depth + 1))
    elif kind == "enum":
        values = [
            v.get("value") for v in node.get("values", []) if isinstance(v, dict)
        ]
        lines.append(f"{pad}enum [{', '.join(map(str, values))}]")
    else:
        lines.append(f"{pad}{kind}")
    return lines


def _load_air(air_path: str) -> tuple[dict, list[str]]:
    """Parse a .air artifact (JSON envelope) without the native lib."""
    raw = json.loads(Path(air_path).read_text())
    meta = {
        "air_version": raw.get("air_version"),
        "dialect": raw.get("dialect"),
        "tokenizer": raw.get("tokenizer"),
        "mask_table": None,
    }
    mt = raw.get("mask_table")
    if isinstance(mt, dict):
        meta["mask_table"] = {
            "entries": len(mt.get("entries", [])),
            "vocab_size": mt.get("vocab_size"),
            "explored": mt.get("explored"),
            "frontier": mt.get("frontier"),
            "budget_exceeded": mt.get("budget_exceeded"),
        }
    return meta, _ir_summary(raw.get("ir", {}))


@mcp.tool()
def agentir_validate_schema(schema_json: str) -> dict:
    """Validate a schema against the AgentIR v0 dialect.

    Returns {"valid": true} or {"valid": false, "error": ...}.
    """
    with tempfile.NamedTemporaryFile(suffix=".air", delete=False) as tmp:
        tmp_path = tmp.name
    try:
        agentir.compile_artifact(schema_json, tmp_path)
        return {"valid": True, "dialect": "agentir-schema/0.1"}
    except agentir.SchemaError as e:
        return {"valid": False, "error": str(e)}
    finally:
        Path(tmp_path).unlink(missing_ok=True)


@mcp.tool()
def agentir_compile_schema(
    schema_json: str,
    tokenizer_json_path: str | None = None,
    output_path: str | None = None,
) -> dict:
    """Compile a schema into a .air artifact.

    With ``tokenizer_json_path`` the artifact binds to that vocabulary
    (fingerprint-checked at serve time). Without it the artifact is
    portable IR — any vocab may serve it. For precomputed mask tables
    use the CLI: ``agentir compile --tokenizer ... --mask-table-budget N``.
    """
    try:
        if tokenizer_json_path:
            session = agentir.compile(schema_json, tokenizer_json_path)
            return {"ok": True, "vocab_size": session.vocab_size()}
        out = output_path or tempfile.mktemp(suffix=".air")
        agentir.compile_artifact(schema_json, out)
        return {"ok": True, "artifact_path": out}
    except (agentir.SchemaError, agentir.TokenizerError, agentir.ArtifactError) as e:
        return {"ok": False, "error": str(e)}


@mcp.tool()
def agentir_inspect_artifact(air_path: str) -> dict:
    """Inspect a .air artifact: metadata, tokenizer binding, mask-table
    coverage, and the grammar IR tree."""
    try:
        meta, ir_lines = _load_air(air_path)
        return {"ok": True, "artifact": meta, "ir": "\n".join(ir_lines)}
    except Exception as e:  # malformed artifact is a tool error, not a crash
        return {"ok": False, "error": str(e)}


@mcp.tool()
def agentir_mask_preview(schema_json: str, tokenizer_json_path: str) -> dict:
    """Compile a schema and report the start-state token mask:
    how many of the vocab's tokens are allowed before any decode."""
    try:
        session = agentir.compile(schema_json, tokenizer_json_path)
        mask = session.bitmask()
        allowed = sum(bin(b).count("1") for b in mask)
        return {
            "ok": True,
            "vocab_size": session.vocab_size(),
            "allowed_at_start": allowed,
            "sample_allowed_ids": session.allowed_ids()[:20],
        }
    except (agentir.SchemaError, agentir.TokenizerError) as e:
        return {"ok": False, "error": str(e)}


def main() -> None:
    mcp.run()


if __name__ == "__main__":
    main()
