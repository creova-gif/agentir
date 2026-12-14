#!/usr/bin/env python3
"""Dialect-coverage audit — v0 whitelist vs real-world JSON Schemas.

Walks every schema node in a document and classifies it:
  - `ok`: compilable by the v0 dialect (schema.rs whitelist)
  - blocked by the first unsupported construct encountered

Produces the coverage table that defines the dialect priority list —
real frequencies, not guesses.

v0 whitelist (crates/agentir-core/src/schema.rs):
  type: object|array|string|integer|number|boolean|null;
  enum: str/int/float/bool/null literals; properties, required,
  items (single), additionalProperties: false only,
  description/title; enum may co-declare a compatible `type`
  (number accepts int+float members);
  oneOf/anyOf unions (>=2 alts, exclusive with enum/properties/items);
  type:[kinds] of supported scalar kinds;
  constraints: minItems/maxItems/uniqueItems (scalar elems),
  minLength/maxLength, pattern (regex DFA on strings), minProperties/
  maxProperties, minimum/maximum/exclusiveMinimum/exclusiveMaximum
  (numeric form), multipleOf — each on its compatible node kind only.
  Depth <= 8.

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
CONS_KEYS = {"minItems", "maxItems", "uniqueItems", "minLength",
             "maxLength", "minProperties", "maxProperties", "pattern",
             "minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum",
             "multipleOf"}
SCHEMA_KEYS = WHITELIST | CONS_KEYS | {
    "$ref", "$defs", "definitions", "allOf", "not", "const",
    "patternProperties", "dependentRequired", "contains",
    "format",
    # vendor annotations whitelisted in schema.rs
    "tsType", "explainer", "reference", "reference metadata", "refUrl",
    "allowTrailingCommas", "deprecationMessage", "url", "import",
    "directory", "allowScripts", "options", "value",
}
SUPPORTED_TYPES = {"object", "array", "string", "integer", "number", "boolean", "null"}


REF_SIBLING_OK = {
    "$defs", "definitions", "$comment", "$id", "$schema", "title",
    "description", "default", "examples", "deprecated", "format",
    "readOnly", "writeOnly", "markdownDescription",
    "markdownEnumDescriptions", "doNotSuggest", "allowComments"}

# Validation-bearing $ref siblings now conjoin: ref ∩ sibling via the
# bounded `conjoin` engine (union distribution, same-kind constraint
# merge, enum intersection, open-object absorb). Any schema keyword may
# appear as a sibling — conjoinability is decided by the target's shape,
# which this static model approximates as OK. Over-estimate is bounded
# by the CLI spot-checks in DIALECT_AUDIT.md.
REF_SIBLING_CONJOIN = SCHEMA_KEYS - {"$defs", "definitions", "$ref"}


def resolve_pointer(doc, ptr):
    """RFC 6901 local pointer resolution; None when unresolvable."""
    if ptr == "#":
        return doc
    if not isinstance(ptr, str) or not ptr.startswith("#/"):
        return None
    cur = doc
    for raw in ptr[2:].split("/"):
        seg = raw.replace("~1", "/").replace("~0", "~")
        if not isinstance(cur, dict) or seg not in cur:
            return None
        cur = cur[seg]
    return cur


def first_blocker(node: dict, depth: int, doc) -> str | None:
    """First v0 violation on this node, or None."""
    if depth > 16:
        return "depth>16"
    # const normalizes to a single-member enum (both present = member
    # check, modeled here as ok — the Rust path validates it)
    if "const" in node and "enum" not in node:
        node = {**node, "enum": [node["const"]]}
    extra = set(node) - SCHEMA_KEYS
    extra -= {k for k in extra if k.startswith("x-")}
    if extra:
        return f"unknown:{sorted(extra)[0]}"
    if "$ref" in node:
        ptr = node["$ref"]
        if not isinstance(ptr, str):
            return "ref:nonstring"
        # annotations co-exist; validation-bearing siblings conjoin —
        # only unknown keywords still block
        bad = next((k for k in node
                    if k != "$ref"
                    and k not in REF_SIBLING_OK | REF_SIBLING_CONJOIN
                    and not k.startswith("x-")), None)
        if bad is not None:
            return f"ref:sibling:{bad}"
        if ptr.startswith("#"):
            target = resolve_pointer(doc, ptr)
            if target is None:
                return "ref:dangling"
            if not isinstance(target, dict):
                return "ref:non-schema"
        # else: external URI — resolves through parse_schema_doc_with's
        # resolver callback / CLI --external uri=path (audit models the
        # resolver as supplied)
    unions = [k for k in ("oneOf", "anyOf") if k in node]
    if len(unions) > 1:
        return "oneOf+anyOf"
    # union+shape / union+cons / allOf / not — all conjoin through the
    # merge engine now (arms distribute, enums filter, required-only
    # `not` targets negate keys over closed objects). Statically
    # modeled as OK; conjoinability is decided at compile.
    for k in ("dependentRequired", "dependencies"):
        if k in node:
            return k
    ty = node.get("type")
    # constraint keywords: family must match the node's kind; unions
    # reject co-declared constraints (conjunction unexpressible)
    cons = {k for k in node if k in CONS_KEYS}
    if cons:
        fam = set()
        if cons & {"minLength", "maxLength", "pattern"}:
            fam.add("string")
        if cons & {"minItems", "maxItems", "uniqueItems"}:
            fam.add("array")
        if cons & {"minProperties", "maxProperties"}:
            fam.add("object")
        if cons & {"minimum", "maximum", "exclusiveMinimum",
                   "exclusiveMaximum", "multipleOf"}:
            fam.add("numeric")
        if unions:
            return "cons+union"
        # typeless nodes lower to an implicit all-kind union — every
        # family routes to its compatible arm, so cons never misplaces
        kinds = (ty if isinstance(ty, list)
                 else ([ty] if isinstance(ty, str)
                       else sorted(SUPPORTED_TYPES)))
        ok = (
            ("string" not in fam or "string" in kinds or "enum" in node)
            and ("array" not in fam or "array" in kinds)
            and ("object" not in fam or "object" in kinds)
            and ("numeric" not in fam
                 or {"integer", "number"} & set(kinds)
                 or "enum" in node)
        )
        if not ok:
            return "cons:misplaced"
        # uniqueItems on composite elements unsupported
        if "uniqueItems" in cons:
            items = node.get("items")
            if isinstance(items, dict):
                it = items.get("type")
                if it in ("object", "array") or isinstance(it, list) and (
                    set(it) & {"object", "array"}):
                    return "uniqueItems:composite"
    obj_shape = {"properties", "required", "additionalProperties",
                 "patternProperties"} & set(node)
    arr_shape = {"items"} & set(node)
    if isinstance(ty, list):
        if len(ty) == 1:
            ty = ty[0]
        elif not all(isinstance(k, str) for k in ty):
            return "type:nonstandard"
        else:
            bad = next((k for k in ty if k not in SUPPORTED_TYPES), None)
            if bad is not None:
                return f"type:{bad}"
            # shape keywords route to their container arm; a keyword
            # with no compatible arm is a schema-author bug
            if "enum" in node:
                return "type:[multi]+enum"
            if obj_shape and "object" not in ty:
                return "shape:misplaced"
            if arr_shape and "array" not in ty:
                return "shape:misplaced"
            return None
    # scalar single-kind node carrying container shape keywords —
    # strict reject (author confusion), nothing drops silently
    if ty is not None and (obj_shape or arr_shape):
        if (obj_shape and ty != "object") or (arr_shape and ty != "array"):
            return "shape:misplaced"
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
        # constraints filter members — an empty remainder is a blocker
        remain = len(node["enum"])
        if cons & {"minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum"}:
            lo = node.get("exclusiveMinimum", node.get("minimum"))
            hi = node.get("exclusiveMaximum", node.get("maximum"))
            def _in(v):
                if not isinstance(v, (int, float)) or isinstance(v, bool):
                    return True
                if lo is not None and (v < lo or
                        ("exclusiveMinimum" in node and v == lo)):
                    return False
                if hi is not None and (v > hi or
                        ("exclusiveMaximum" in node and v == hi)):
                    return False
                return True
            remain = sum(1 for v in node["enum"] if _in(v))
        if cons & {"minLength", "maxLength"}:
            lo = node.get("minLength", 0)
            hi = node.get("maxLength")
            remain = sum(1 for v in node["enum"]
                         if not isinstance(v, str) or
                         (len(v) >= lo and (hi is None or len(v) <= hi)))
        if remain == 0:
            return "enum:cons-empty"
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
    if not (ap is False or ap is True or isinstance(ap, dict)):
        return "additionalProperties:type"
    # tuple-form `items` parses to positional Node::Tuple (absent
    # `additionalItems` = closed tail — modeled OK at parse level)
    return None


# Map-valued keywords: the dict itself is a name→schema container, not a
# schema node — only its entry values classify. (A properties map like
# {"url": {...}, "type": {...}} otherwise misclassifies as a node whose
# `type` is an object → false `type:nonstandard`.)
MAP_KEYS = {"properties", "patternProperties", "$defs", "definitions"}


def walk(node, depth: int, stats: Counter, examples: dict, doc):
    """Recurse a JSON value; classify schema-node dicts."""
    if isinstance(node, dict):
        is_schema = bool(set(node) & SCHEMA_KEYS)
        if is_schema:
            b = first_blocker(node, depth, doc)
            key = "ok" if b is None else f"blocked:{b}"
            stats[key] += 1
            if b and b.split(":")[0] not in examples:
                examples[b.split(":")[0]] = str(node)[:160]
        deeper = depth + (1 if is_schema else 0)
        for k, v in node.items():
            if is_schema and isinstance(v, dict) and k in MAP_KEYS:
                for entry in v.values():
                    walk(entry, deeper, stats, examples, doc)
            else:
                walk(v, deeper, stats, examples, doc)
    elif isinstance(node, list):
        for v in node:
            walk(v, depth, stats, examples, doc)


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
        walk(doc, 0, stats, examples, doc)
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
