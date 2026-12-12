#!/usr/bin/env python3
"""Dialect-coverage audit — v0 whitelist vs real-world JSON Schemas.

Walks every schema node in a document and classifies it:
  - `ok`: compilable by the v0 dialect (schema.rs whitelist)
  - blocked by the first unsupported construct encountered

Produces the coverage table that defines the v1 dialect priority list —
real frequencies, not guesses.

v0 whitelist (crates/agentir-core/src/schema.rs):
  type: object|array|string|integer; enum: str/int literals only;
  properties, required, items (single), additionalProperties: false only,
  description/title. Enum may not combine with `type`. Depth <= 8.

Usage: python3 benchmarks/dialect_audit.py FILE.json [FILE2.json ...]
"""
from __future__ import annotations

import json
import sys
from collections import Counter

WHITELIST = {"type", "enum", "properties", "required", "items",
             "additionalProperties", "description", "title",
             # ignorable annotations (whitelist, dropped at compile)
             "default", "$comment", "$id", "$schema", "examples",
             "deprecated", "format", "readOnly", "writeOnly",
             "markdownDescription", "markdownEnumDescriptions",
             "doNotSuggest", "allowComments"}
SCHEMA_KEYS = WHITELIST | {
    "$ref", "$defs", "definitions", "anyOf", "oneOf", "allOf", "not",
    "pattern", "minLength", "maxLength", "minimum", "maximum", "multipleOf",
    "patternProperties", "dependentRequired", "contains", "format",
}
SUPPORTED_TYPES = {"object", "array", "string", "integer"}


def first_blocker(node: dict, depth: int) -> str | None:
    """First v0 violation on this node, or None."""
    if depth > 8:
        return "depth>8"
    extra = set(node) - SCHEMA_KEYS
    extra -= {k for k in extra if k.startswith("x-")}
    if extra:
        return f"unknown:{sorted(extra)[0]}"
    if "$ref" in node:
        return "$ref"
    for k in ("anyOf", "oneOf", "allOf", "not"):
        if k in node:
            return k
    for k in ("pattern", "minLength", "maxLength", "minimum", "maximum",
              "multipleOf", "patternProperties", "dependentRequired"):
        if k in node:
            return k
    ty = node.get("type")
    if isinstance(ty, list):
        return "type:[multi]"
    if ty is not None and not isinstance(ty, str):
        return "type:nonstandard"
    if ty is not None and ty not in SUPPORTED_TYPES:
        return f"type:{ty}"
    if "enum" in node:
        if not node["enum"]:
            return "enum:empty"
        kinds = set()
        for v in node["enum"]:
            if not isinstance(v, (str, int)) or isinstance(v, bool):
                return f"enum:{type(v).__name__}"
            kinds.add("string" if isinstance(v, str) else "integer")
        # type may co-declare when every member's kind matches
        if ty is not None and kinds != {ty}:
            return "enum+type-mismatch"
    if "required" in node and not isinstance(node["required"], list):
        return "required:non-array"
    ap = node.get("additionalProperties", False)
    if ap is not False:
        return "additionalProperties"
    if "items" in node and isinstance(node["items"], list):
        return "items:tuple"
    return None


def walk(node, depth: int, stats: Counter, examples: dict):
    """Recurse a JSON value; classify schema-node dicts."""
    if isinstance(node, dict):
        is_schema = bool(set(node) & SCHEMA_KEYS)
        if is_schema:
            b = first_blocker(node, depth)
            key = "ok" if b is None else f"blocked:{b}"
            stats[key] += 1
            if b and b.split(":")[0] not in examples:
                examples[b.split(":")[0]] = str(node)[:160]
        for v in node.values():
            walk(v, depth + (1 if is_schema else 0), stats, examples)
    elif isinstance(node, list):
        for v in node:
            walk(v, depth, stats, examples)


def main() -> None:
    for path in sys.argv[1:]:
        if path.endswith((".yaml", ".yml")):
            try:
                import yaml
            except ImportError:
                print(f"{path}: skipped (pyyaml unavailable)")
                continue
            doc = yaml.safe_load(open(path))
        else:
            doc = json.load(open(path))
        stats: Counter = Counter()
        examples: dict = {}
        walk(doc, 0, stats, examples)
        ok = stats["ok"]
        total = sum(stats.values())
        print(f"\n=== {path} — {total} schema nodes, {ok} v0-compatible "
              f"({ok / total * 100:.1f}%) ===")
        for k, n in stats.most_common():
            print(f"  {n:6d}  {k}")
        for b, ex in sorted(examples.items()):
            print(f"  e.g. {b}: {ex}")


if __name__ == "__main__":
    main()
