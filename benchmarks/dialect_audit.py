#!/usr/bin/env python3
"""Dialect-coverage audit — v0 whitelist vs real-world JSON Schemas.

Walks every schema node in a document and classifies it:
  - `ok`: compilable by the v0 dialect (schema.rs whitelist)
  - blocked by the first unsupported construct encountered

Produces the coverage table that defines the v1 dialect priority list —
real frequencies, not guesses.

v0 whitelist (crates/agentir-core/src/schema.rs):
  type: object|array|string|integer|number|boolean|null;
  enum: str/int/float/bool/null literals; properties, required,
  items (single), additionalProperties: false only,
  description/title; enum may co-declare a compatible `type`
  (number accepts int+float members);
  oneOf/anyOf unions (>=2 alts, exclusive with enum/properties/items);
  type:[kinds] of supported scalar kinds. Depth <= 8.

Usage: python3 benchmarks/dialect_audit.py FILE.json [FILE2.json ...]
"""
from __future__ import annotations

import json
import sys
from collections import Counter

WHITELIST = {"type", "enum", "properties", "required", "items",
             "additionalProperties", "description", "title",
             "oneOf", "anyOf",
             # ignorable annotations (whitelist, dropped at compile)
             "default", "$comment", "$id", "$schema", "examples",
             "deprecated", "format", "readOnly", "writeOnly",
             "markdownDescription", "markdownEnumDescriptions",
             "doNotSuggest", "allowComments"}
SCHEMA_KEYS = WHITELIST | {
    "$ref", "$defs", "definitions", "allOf", "not",
    "pattern", "minLength", "maxLength", "minimum", "maximum", "multipleOf",
    "patternProperties", "dependentRequired", "contains", "format",
}
SUPPORTED_TYPES = {"object", "array", "string", "integer", "number", "boolean", "null"}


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
    unions = [k for k in ("oneOf", "anyOf") if k in node]
    if len(unions) > 1:
        return "oneOf+anyOf"
    if unions and ({"enum", "properties", "items"} & set(node)):
        return f"{unions[0]}+shape"
    for k in ("allOf", "not"):
        if k in node:
            return k
    for k in ("pattern", "minLength", "maxLength", "minimum", "maximum",
              "multipleOf", "patternProperties", "dependentRequired"):
        if k in node:
            return k
    ty = node.get("type")
    if isinstance(ty, list):
        # `type` arrays lower to scalar-kind unions (string/integer only)
        if len(ty) == 1:
            ty = ty[0]
        elif ({"enum", "properties", "items"} & set(node)):
            return "type:[multi]+shape"
        elif not all(isinstance(k, str) for k in ty):
            return "type:nonstandard"
        else:
            bad = next((k for k in ty if k not in SUPPORTED_TYPES - {"object", "array"}), None)
            if bad is not None:
                return f"type:{bad}"
    if ty is not None and not isinstance(ty, str):
        return "type:nonstandard"
    if ty is not None and ty not in SUPPORTED_TYPES:
        return f"type:{ty}"
    if "enum" in node:
        if not node["enum"]:
            return "enum:empty"
        kinds = set()
        for v in node["enum"]:
            if isinstance(v, bool):
                kinds.add("boolean")
            elif isinstance(v, (dict, list)):
                return f"enum:{type(v).__name__}"
            elif v is None:
                kinds.add("null")
            elif isinstance(v, int):
                kinds.add("integer")
            elif isinstance(v, float):
                kinds.add("number")
            elif isinstance(v, str):
                kinds.add("string")
        # type may co-declare when every member kind is compatible —
        # `number` covers int+float members
        if ty is not None:
            compat = {k: {k} for k in ("string", "boolean", "null")}
            compat["integer"] = {"integer"}
            compat["number"] = {"integer", "number"}
            if ty not in compat or not kinds <= compat[ty]:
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
