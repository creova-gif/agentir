#!/usr/bin/env python3
"""Build the AW-IR workflow corpus — benchmarks/workflows/*.awir.

Regenerates every document deterministically from the schema source
below: compiles each schema to a .air artifact, embeds the serialized
artifact JSON, and binds it with the `sha256` content hash
(agentir.hash_artifact — the same convention the CLI uses).

Usage: python3 benchmarks/workflows/build_corpus.py
Requires: the agentir native module (maturin-built wheel).
"""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

import agentir

OUT = Path(__file__).resolve().parent


def _artifact(schema: dict) -> tuple[dict, str]:
    with tempfile.NamedTemporaryFile(suffix=".air", delete=False) as f:
        air_path = f.name
    agentir.compile_artifact(json.dumps(schema), air_path)
    air = json.loads(Path(air_path).read_bytes())
    return air, agentir.hash_artifact(json.dumps(air))


def _doc(
    workflow_id: str,
    purpose: str,
    schemas: dict[str, dict],
    nodes: list[dict],
    edges: list[dict],
    kv_prefixes: list[dict] | None = None,
) -> dict:
    artifacts = []
    for aid, schema in schemas.items():
        air, h = _artifact(schema)
        artifacts.append({"id": aid, "sha256": h, "artifact": air})
    doc: dict = {
        "awir_version": "0.1",
        "workflow_id": workflow_id,
        "version": "0.1.0",
        "source_framework": "raw",
        "meta": {"purpose": purpose, "provenance": "synthetic hand-authored corpus (no PII)"},
        "schema_artifacts": artifacts,
        "nodes": nodes,
        "edges": edges,
    }
    if kv_prefixes:
        doc["kv_prefixes"] = kv_prefixes
    return doc


def _fnv1a(text: str) -> str:
    h = 0xCBF29CE484222325
    for b in text.encode():
        h ^= b
        h = (h * 0x00000100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"fnv1a:{h:016x}"


CORPUS: list[dict] = [
    _doc(
        "invoice-audit",
        "nested object+array+enum schema; llm_step -> tool_call -> terminate",
        {
            "invoice-args": {
                "type": "object",
                "properties": {
                    "invoice_id": {"type": "string"},
                    "currency": {"enum": ["USD", "EUR", "GBP"]},
                    "total_cents": {"type": "integer"},
                    "line_items": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "sku": {"type": "string"},
                                "qty": {"type": "integer"},
                            },
                            "required": ["sku", "qty"],
                        },
                    },
                },
                "required": ["invoice_id", "currency", "total_cents", "line_items"],
            }
        },
        [
            {
                "id": "audit",
                "type": "llm_step",
                "schema_artifact": "invoice-args",
                "prompt": "Extract the invoice fields into the audit schema.",
            },
            {"id": "submit", "type": "tool_call", "tool": "ledger_submit", "input_from": "audit"},
            {"id": "done", "type": "terminate", "output_from": "submit"},
        ],
        [{"from": "audit", "to": "submit"}, {"from": "submit", "to": "done"}],
    ),
    _doc(
        "kv-handoff",
        "two llm_steps sharing one kv_prefix (identical prompts) -> "
        "cross-step PrefixCache hit path",
        {
            "handoff-args": {
                "type": "object",
                "properties": {
                    "status": {"enum": ["ready", "blocked", "done"]},
                    "notes": {"type": "string"},
                },
                "required": ["status"],
            }
        },
        [
            {
                "id": "plan",
                "type": "llm_step",
                "schema_artifact": "handoff-args",
                "prompt": "Summarize the handoff state.",
                "kv_prefix": "shared-context",
            },
            {
                "id": "verify",
                "type": "llm_step",
                "schema_artifact": "handoff-args",
                "prompt": "Summarize the handoff state.",
                "kv_prefix": "shared-context",
            },
            {"id": "commit", "type": "tool_call", "tool": "store", "input_from": "verify"},
            {"id": "done", "type": "terminate", "output_from": "commit"},
        ],
        [
            {"from": "plan", "to": "verify"},
            {"from": "verify", "to": "commit"},
            {"from": "commit", "to": "done"},
        ],
        kv_prefixes=[{"id": "shared-context", "hash": _fnv1a("Summarize the handoff state.")}],
    ),
    _doc(
        "order-lookup",
        "enum+integer constrained schema; single llm_step replay-safe workflow",
        {
            "order-args": {
                "type": "object",
                "properties": {
                    "order_id": {"type": "string"},
                    "priority": {"type": "integer"},
                    "channel": {"enum": ["web", "phone", "email"]},
                },
                "required": ["order_id", "priority", "channel"],
            }
        },
        [
            {
                "id": "lookup",
                "type": "llm_step",
                "schema_artifact": "order-args",
                "prompt": "Produce the order lookup arguments.",
            },
            {"id": "fetch", "type": "tool_call", "tool": "orders_api", "input_from": "lookup"},
            {"id": "done", "type": "terminate", "output_from": "fetch"},
        ],
        [{"from": "lookup", "to": "fetch"}, {"from": "fetch", "to": "done"}],
    ),
]


def main() -> None:
    for doc in CORPUS:
        path = OUT / f"{doc['workflow_id']}.awir"
        path.write_text(json.dumps(doc, indent=2, sort_keys=True) + "\n")
        print(f"wrote {path.name} ({len(doc['schema_artifacts'])} artifact(s))")


if __name__ == "__main__":
    main()
