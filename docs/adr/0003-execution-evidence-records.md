# ADR-0003: Execution evidence records in AW-IR `meta.executions`
- **Status:** Accepted
- **Owner:** Justin Mafie
- **Date:** 2026-12-10

## Context
moat-C (switching costs) hypothesizes that accumulated verification
evidence — conformance history, artifact lineage, replay-able run
records — becomes expensive for a customer to migrate. For that to be
true the evidence must live somewhere portable and durable. Options:
(a) an external evidence store/service, (b) a sidecar record format,
(c) the AW-IR document itself accumulating `meta.executions` records.

## Decision
Records are appended to the AW-IR document's `meta.executions` array
(schema `agentir-exec/0.1`, spec in docs/architecture/AW_IR.md).
`RunResult::evidence(doc, run_id, recorded_at)` in `awexec.rs` is a
pure function producing the record; `agentir awir run --evidence-out
OUT` performs a JSON-level merge (input never modified, prior records
preserved verbatim). Loaders tolerate `meta.executions` without
validation — evidence is data, never an execution input.

Key properties:
- deterministic core — identical runs give identical records modulo
  caller-supplied `run_id`/`recorded_at` (the executor owns no clock);
- fnv1a-64/DefaultHasher fingerprints — integrity and lineage, not
  signatures (consistent with the `sha256`-named fields elsewhere);
- per-event artifact hashes bind each step to the exact artifact that
  constrained it, so a record is auditable against the document.

## Alternatives Considered
- **External evidence store:** rejected for v0 — creates an infra
  dependency and a second source of truth before the record schema has
  proven itself. The doc-embedded record can be mirrored into a store
  later without format change.
- **Sidecar evidence files:** rejected — a detached file drifts from
  the doc it certifies; embedding keeps lineage atomic (the record and
  the fingerprinted subject live in one artifact).
- **Typed serializer on `AwDoc` for write-back:** rejected — the
  JSON-level merge is ~40 lines and preserves unmodeled fields; a
  typed round-trip serializer is real surface area for zero benefit
  at v0.
- **Recording failed runs:** deferred — `RunResult` only exists on
  success; failure evidence needs partial-trace capture, a separate
  design decision (`status` field reserves the slot).

## Consequences & Failure Modes
- moat-C milestone "execution-trace schema in AW-IR meta" is met with
  shipped code + tests; maturity M1 → M2 (prototype with evidence).
- Documents grow with each recorded run — bounded by record size
  (~KBs); a retention/compaction policy is a future decision, not v0.
- Failure mode: consumers treat `conformant` as a signature-grade
  guarantee → mitigated by docs wording (fnv1a = integrity, not a
  signature) and the honest-hash convention already in AW_IR.md.
- Failure mode: `meta.executions` grows a second writer with a
  divergent schema → the `record` version field is the guard; loaders
  already tolerate unknown record versions (no validation).
