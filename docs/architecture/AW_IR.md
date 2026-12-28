# AW-IR v0 — Agent Workflow IR artifact format

Status: **v0 implemented** (parse + validate + reference executor).
Provisional per `docs/product/MASTER_PLAN.md` §10; expected 2–3 breaking
revisions before stabilization (MASTER_PLAN §17 risk table).

AW-IR is the workflow-layer artifact: a portable, versioned description of
an agent workload — LLM steps, tool calls, control flow, and the compiled
`.air` schema artifacts that constrain each generative step. Single-schema
`.air` artifacts remain the leaf format; AW-IR is the graph that composes
them.

## Envelope

`.awir` files are JSON documents:

```json
{
  "awir_version": "0.1",
  "workflow_id": "support-triage",
  "version": "0.1.0",
  "source_framework": "raw",
  "meta": {
    "verification": "tested",
    "compiled_at": "2026-12-08T00:00:00Z",
    "tokenizer": "optional label"
  },
  "kv_prefixes": [{ "id": "p1", "hash": "fnv1a:..." }],
  "schema_artifacts": [
    { "id": "sa1", "sha256": "content-hash", "artifact": { "...": ".air JSON" } }
  ],
  "nodes": [ ... ],
  "edges": [ ... ]
}
```

- `awir_version` — semver, currently `"0.1"`. Loaders MUST reject unknown
  major versions (`VersionSkew`).
- `source_framework` — known enum (`raw`, `langchain`, `llamaindex`,
  `crewai`, `autogen`, `openai-tools`, `json-schema`) or `raw`; unknown
  strings compile to `raw` with a warning, never a silent mis-parse
  (MASTER_PLAN §10). `openai-tools`/`json-schema` mark documents
  produced by `agentir awir import`.
- `meta.verification` — `tested` | `verified` | `certified`. v0 emits only
  `tested`; `verified` requires the Phase-3 harness; `certified` is
  aspirational and treated as `tested` by loaders.
- `sha256` fields carry a non-cryptographic content hash (DefaultHasher,
  same primitive as `vocab_fingerprint`) — integrity check, not a
  signature. Named `sha256` for forward-compat; v0 is honest that it is
  not SHA-256.

## Nodes

| `type`         | Purpose                                            | Key fields |
|----------------|----------------------------------------------------|------------|
| `llm_step`     | Constrained generation step                        | `schema_artifact` (ref), `prompt`, `kv_prefix` (opt) |
| `tool_call`    | Deterministic tool invocation                      | `tool`, `args_schema_artifact` (opt), `input_from` |
| `branch`       | Conditional control flow                           | `condition`, `cases[]` |
| `repeat`       | Bounded repetition of a single body node           | `body`, `max_iterations`, `until` (opt) |
| `parallel_join`| Fan-out/fan-in                                     | `branches[]` |
| `terminate`    | Workflow end; emits final output                   | `output_from` |

v0 executor supports the **sequential chain** `llm_step → tool_call → … →
terminate`, **`branch` routing with declared cases**, and **bounded
`repeat` loops** (below). `parallel_join` parses and validates but the
executor rejects it with `IRUnsupported` — fan-out is a scheduler
decision (ADR-0002), not an executor one.

### Branch semantics

`{"type":"branch","condition":"<ptr>","cases":[{"eq":<lit>,"to":<node>} |
{"op":"<op>","value":<lit>,"to":<node>} | {"default":true,"to":<node>}]}`.
`condition` is a JSON pointer (`"/severity"`; a bare `"severity"` is
treated as `"/severity"`) resolved against the **sole control
predecessor's output**, which must be JSON. `{"eq":<lit>}` is sugar for
`{"op":"eq","value":<lit>}`. The operator set is the §10a contract —
`eq`, `ne`, `exists` (pointer resolves), `lt`, `gt` — evaluated
deterministically on scalars, never LLM-in-the-loop. `lt`/`gt` compare
numbers numerically and strings lexically; mismatched or non-scalar
operands never match. A pointer that resolves nothing matches only `ne`.
Cases evaluate in order: first match wins; a `default` case is the
fallback. Guarantees, all checked loudly:

- every `cases[].to` must be a declared **control successor** of the
  branch (load-time `IRInvalid`) — edges remain the honest control
  graph; cases only select among it;
- a case with no `eq`, `op`, or `default`, or an `op` outside the set,
  is a load-time `IRInvalid`;
- a control successor no case reaches is a load-time **warning**
  (dead path, visible not silent);
- resolved value matches no case and no `default` exists →
  runtime `IRInvalid` dead-end — never a guessed route;
- a branch with **no cases** (e.g. an imported `router:*` condition)
  still parses but fails `IRUnsupported` at execution — the import is
  lossless, the semantics aren't fabricatable;
- the routing decision (`resolved` + `took`) is recorded as a `branch`
  trace event, so evidence capture shows *which* arm ran and *why*.

### Repeat semantics

`{"type":"repeat","body":"<node>","max_iterations":<n>,"until":
{"condition":"<ptr>","op":"<op>","value":<lit>}}`. The `body` names a
single-node subroutine — an `llm_step` or `tool_call` — dispatched
through the same path as a linear step, once per iteration. After each
iteration the `until` predicate (same operator set as `branch`, minus
`default`) evaluates against the body's output; the loop exits early on
a match, else `max_iterations` bounds it. With no `until` the body runs
exactly `max_iterations` times.

The loop is *internal to the repeat node*: `body` is declared as a
control successor of the repeat (edges stay the truth — same rule as
branch cases), the repeat's only other control successor is the **exit
edge**, and no `body → repeat` edge exists. The control graph therefore
stays a DAG and "unbounded cycles are a compile error" remains intact.
This covers the agent self-loop shape: poll/retry a step until its
output satisfies an exit predicate. Checked loudly:

- `max_iterations` must be ≥ 1 — 0 is not a bound (`IRInvalid`);
- `body` must be a declared control successor of the repeat and its
  **sole** entry edge must come from the repeat (`IRInvalid` — a body
  reachable from two places has ambiguous ownership);
- `body` must have no outgoing control edges — v0 bodies are single
  nodes (`IRInvalid`); bodies that are `branch`/`repeat`/
  `parallel_join` are well-formed but unsupported (`IRUnsupported`);
- a `terminate` body is malformed (`IRInvalid`);
- `until` on a body that emits non-JSON is a runtime `IRInvalid` — the
  predicate cannot be evaluated honestly;
- the repeat emits a `repeat` trace event
  (`{"body", "iterations", "exited_on": "until"|"max_iterations"}`) and
  binds its output to the body's last output, so `input_from` continues
  the name-binding contract through the loop.

### `<runtime>`/`pin` stance (spec §10a vs v0)

§10a prescribes `<runtime>` placeholders for trace-imported docs and a
`pin` marker distinguishing declared constants from captured outputs. In
v0 the distinction has nowhere to hide: **the format has no constant
fields that could embed observed outputs** — `llm_step.prompt` and
`cases[].value` are author-declared constants by definition, and every
runtime value binds *by name* (`input_from`/`output_from`). An unknown
binding name — including the literal string `"<runtime>"` — is a
load-time `IRInvalid`, not a silent constant. `pin` marking lands with
the trace-import path when it can carry observed outputs; until then a
`pin`/`runtime` marker in a doc is ordinary data and gets no special
semantics.

## Edges

`{"from": "<node_id>", "to": "<node_id>", "kind": "control" | "data"}`.
`control` edges form the execution DAG; `data` edges annotate value flow
(`input_from`/`output_from` are sugar resolved to `data` edges at load).

## Validation (compile/load time, never silent)

| Check                          | Error              |
|--------------------------------|--------------------|
| `awir_version` major ≠ 0       | `VersionSkew`      |
| Unknown node `type`            | `IRUnsupported`    |
| Cycle in control edges         | `IRCycle`          |
| Edge endpoint not in `nodes`   | `IRInvalid`        |
| `schema_artifact`/`kv_prefix` ref missing | `ArtifactMissing` / `PrefixInvalid` |
| Artifact content-hash mismatch | `ArtifactCorrupt`  |
| Branch case targets a non-successor | `IRInvalid` (load) |
| Branch case missing `eq`/`op`/`default`, or unknown `op` | `IRInvalid` (load) |
| Repeat `max_iterations` < 1, or body not a sole-owned declared successor | `IRInvalid` (load) |
| `branch`/`repeat`/`parallel_join` as repeat body | `IRUnsupported` (load) |
| Executor hits `parallel_join`, or a case-less `branch` | `IRUnsupported` |
| Branch resolves to no case and has no default | `IRInvalid` (runtime) |
| `until` predicate on non-JSON body output | `IRInvalid` (runtime) |
| llm_steps share `kv_prefix` id with different prompts | `PrefixConflict` (load) |
| `kv_prefix` content diverges across runs sharing a `PrefixCache` | `StalePrefix` (runtime) |
| Declared `fnv1a:` prefix hash ≠ prompt hash | warning (non-fatal) |

## Executor placement (Phase-2 decision A-1)

Decision: **in-process reference executor** (`agentir_core::awexec`) for
v0. Rationale: the Phase-2 gate requires one workload end-to-end via the
artifact; runtime-plugin placement (vLLM/SGLang hooks) is Phase-4 scope and
the runtime-control probe (`docs/research/runtime-control-probe.md`) shows
both hooks exist but are unstable APIs. The executor is trait-seamed
(`Generator`, `ToolRunner`) so a runtime plugin can supply real decoding
later without format changes.

## KV-prefix semantics (v0 prototype)

`kv_prefixes[]` declares shareable prefix IDs; `llm_step.kv_prefix`
references one. v0 binds prefix *content* to the step's `prompt` text,
hashed FNV-1a (`fnv1a:<hex>` — the `hash` field may declare the expected
value; mismatch is a load-time warning, not fatal, since hash semantics
are provisional).

Rules enforced today:

- All `llm_step`s referencing one prefix id MUST have identical prompts
  → otherwise `PrefixConflict` at load.
- The executor accounts every prefix use in a [`PrefixCache`]
  (hit/miss counters, trace field `prefix_reused`). Sharing one cache
  across `run()` calls via `Executor::with_prefix_cache` models
  **cross-turn reuse**: turn N+1 hits what turn N registered.
- Same prefix id + different content under a shared cache →
  `StalePrefix` — the executor refuses to reuse KV that does not match.

This is the accounting/verification half of the Phase-2
cross-turn-reuse gate; actual KV-cache reuse inside a serving runtime
lands with the runtime-plugin integration (ADR-0002).

## Importers (`awir import`)

External specs convert to `.awir` documents — the on-ramp that makes
AW-IR the exchange format (moat-B). `agentir awir import FILE
--out doc.awir` accepts:

- `json-schema` — a bare JSON Schema becomes one `llm_step` (artifact
  `args`), followed by an optional `tool_call` (`--tool NAME`) and a
  `terminate`. Also the auto-detected default.
- `openai-tools` — an OpenAI `tools`/`functions` spec
  (`{"tools":[…]}`, a bare tool array, one `{"type":"function",…}`
  object, or a bare `{"name",…,"parameters"}` function). Each function
  becomes `llm_step` (its `parameters` schema) → `tool_call` named after
  the function, chained sequentially to `terminate`. Sequential import
  is the v0 model — `parallel` remains unexecuted; `branch` executes
  when the imported or authored doc declares `cases` (router imports
  don't, so they still reject honestly).
- `langgraph` — a `get_graph().to_json()` dump (`{"nodes":[…],
  "edges":[…]}`). `__start__`/`__end__` map to implicit entry +
  `terminate`; plain edges become `control` edges; conditional edges
  group into a synthetic `branch-<src>` node (parses; since router
  conditions carry no evaluable `cases`, the executor still rejects
  it honestly). An optional top-level `schemas` object binds
  `{node_id: schema}` → `llm_step`; unmarked nodes import as
  `tool_call`s (prompts/tool impls live in user code — the dump carries
  none). Cyclic graphs fail DAG validation: v0's only loop is the
  authored `repeat` node, and the importer never invents one — a cyclic
  export must be re-authored as a bounded `repeat` by hand.

Every schema compiles to an embedded `.air` artifact with a content
hash and a `source_schema` provenance copy; `--tokenizer`/
`--mask-table-budget` bind a vocab the same way `agentir compile` does.
Non-structural source fields (function descriptions, node `data`
objects, edge extras, conditional-edge payloads) are preserved verbatim
under `meta.imports.*` — enough to reconstruct the original spec. The
importer re-parses its own output with `parse_awir` before writing — an
emitted doc can never fail validation.

`agentir awir export FILE --to <fmt> --out spec.json` is the
round-trip half: structure regenerates from nodes/edges/artifacts and
non-structural fields restore from `meta.imports` provenance. Missing
provenance (e.g. a hand-written doc, or one imported before
provenance recording) fails loudly rather than guessing.

Verified (2026-12-11): lossless round-trips on both importers —
`spec → import → export → canonical-JSON compare` is identical for a
2-function OpenAI tools spec (descriptions + `strict` restored from
provenance) and a real LangGraph `to_json` dump (nodes, edges,
conditional edges, and the `schemas` sidecar all equal). The LangGraph
doc also replay-verifies up to its `branch` node (5 tokens
mask-checked, then honest `unsupported node type` rejection).

## Generation drivers (`awir run`)

The `Generator` trait has three drivers today:

- **Replay** (`--replay`): scripted token ids, each checked against the
  live mask — a conformance proof, not generation.
- **Model** (`--model` + `--endpoint`): one OpenAI-compatible
  `/chat/completions` request per `llm_step`. With
  `--response-format json_schema` (default) the endpoint receives the
  step's JSON Schema (reconstructed losslessly from the `.air` IR via
  `Node::to_json_schema`) as a `response_format` constraint; the
  returned text is re-encoded through the bound vocab and **every
  token is mask-checked** — generate-then-verify. The artifact remains
  the authority: any token the model emits that the schema forbids
  fails the run. `--response-format none` sends a plain completion
  with the schema inlined in the prompt.
- **First-allowed** (default, no `--model`): deterministic
  pipeline smoke test — NOT a model.

Decode fidelity note: executor output text uses joint BPE decode
(`Vocab::decode`), not per-token concatenation — merges spanning token
boundaries (e.g. absorbed spaces) decode correctly.

Provider notes (measured against Ollama qwen3.5, 2026-12-10):
- **Reasoning models burn `max_tokens` thinking before content.** A
  `finish_reason: length` response yields empty `message.content` —
  the adapter fails honestly (`provider returned empty content`),
  never a silent pass. Budget step tokens generously for thinking
  models, or prefer non-thinking models for structured steps.
- The harness sends a structured-output system prompt plus the step
  prompt — provider "guidance" is instruction-level. The mask check
  verifies what the model actually emitted regardless of what the
  provider was asked to do; that is the verification claim.
- Verified e2e: `response_format=json_schema` and `none` both produced
  schema-conforming tool calls; every emitted token re-encoded and
  mask-checked, `finish()` accepted (moat-A evidence).

## Execution evidence (`meta.executions`, `agentir-exec/0.1`)

A run can append an evidence record to the document's `meta.executions`
array — the document accumulates its own conformance trail (moat-C:
verified workflow history + artifact lineage). `agentir awir run
--evidence-out OUT.awir` writes a copy of the source doc with the new
record appended; the input file is never modified, and prior records
survive verbatim (JSON-level merge). `--run-id ID` binds the record to
a caller-supplied identity (CI run, deployment, experiment).

```json
"meta": {
  "executions": [{
    "record": "agentir-exec/0.1",
    "run_id": "optional caller string",
    "recorded_at": "optional caller string (executor owns no clock)",
    "workflow_id": "support-triage",
    "workflow_version": "0.1.0",
    "source_framework": "raw",
    "doc_fingerprint": "16-hex — canonical workflow+graph hash",
    "generator": {"kind": "openai_chat_completions",
                  "model": "qwen3.5:latest",
                  "endpoint": "http://localhost:11434/v1",
                  "response_format": "json_schema"},
    "status": "conformant",
    "executed": ["draft", "route", "done"],
    "events": [{
      "node": "draft", "kind": "llm_step",
      "schema_artifact": "triage-args",
      "artifact_hash": "16-hex or null (unhashed artifact)",
      "tokens": 22, "output": "...", "output_hash": "fnv1a-64 hex",
      "tool": null, "kv_prefix": "p1", "prefix_reused": true
    }],
    "output": "...",
    "output_hash": "fnv1a-64 hex"
  }]
}
```

Semantics:

- **Deterministic core.** `RunResult::evidence(doc, run_id,
  recorded_at)` is a pure function of the doc + trace; identical runs
  produce identical records except caller-supplied identity/time
  fields. Hashes are fnv1a-64 / DefaultHasher — integrity and lineage,
  not signatures (same convention as `sha256` fields).
- **Evidence is data, not input.** Loaders tolerate `meta.executions`
  without validation — records never influence execution. A doc with
  50 accumulated records parses and runs identically.
- **`status` is the verification claim.** Three values:
  - `conformant` — mask-checked run reached `terminate`.
  - `violated` — the run produced output the artifact rejected:
    `error_kind` ∈ `masked` (a replayed/provider token outside the
    live mask), `dead_end`, `incomplete_output`. This is the
    auditable event the trail exists for.
  - `failed` — infra faults, not conformance verdicts: `error_kind`
    ∈ `tool`, `generator`, `mask_backend`, `stale_prefix`,
    `artifact_corrupt`, `internal`.
- **Failed runs are recorded too.** `Executor::failure_evidence(doc,
  err, …)` emits a record from the executor's retained partial state:
  `events` covers only nodes that completed, `failed_at` names the
  node the run died in (the last `executed` entry with no matching
  event), `error`/`error_kind` carry the cause, and `output` /
  `output_hash` are null. `--evidence-out` writes a record on failure
  exactly as on success. A trail that only records successes would be
  self-serving.
- **Generator provenance.** `generator` names what produced the tokens
  via `Generator::describe()`: `openai_chat_completions` records
  `model`/`endpoint`/`response_format` for live provider runs, `replay`
  records the trace `source`, `first_allowed` marks the reference
  generator. It carries no credentials — never the api-key env name or
  value. `null` when the generator supplies no description.
- **Lineage chain.** `doc_fingerprint` + per-event `artifact_hash`
  bind the record to the exact workflow and artifacts that produced
  it — an auditor can verify a record belongs to this document without
  trusting the writer.
- **Retention: tombstone compaction.** `meta.executions` grows one
  record per run and records carry full output text — unbounded.
  `agentir awir compact FILE --keep N --out OUT` folds all but the
  newest N records into one `agentir-exec-compaction/0.1` tombstone:

  ```json
  {"record": "agentir-exec-compaction/0.1",
   "compacted": 47,
   "status_counts": {"conformant": 44, "violated": 2, "failed": 1},
   "first_recorded_at": "...", "last_recorded_at": "..."}
  ```

  Policy: records are data, never input — compaction changes nothing
  about how a doc parses or executes. Nothing is silently deleted: the
  tombstone preserves *that* K records existed, their status
  distribution, and their time bounds; repeat compactions merge prior
  tombstones (counts fold forward). Auditors needing full detail keep
  the pre-compaction doc — compaction is opt-in, never automatic, and
  never in-place.
- **Export / portability.** `agentir awir export-evidence FILE --out
  trail.jsonl` dumps `meta.executions` to JSONL — one record per line,
  each stamped with `workflow_id` + `doc_fingerprint` so an external
  audit store keys the trail to the exact document version. Tombstones
  export like records (compacted history stays visible). Evidence
  lives in the doc but is never hostage to it — this is the data-
  portability path the switching-cost story depends on.
