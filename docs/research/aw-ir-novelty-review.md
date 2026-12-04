# Spike: AW-IR novelty review (Phase-1a)

Date: 2026-12-04. Method: web search over agent-orchestration IR prior art.
Question the spike answers: is "agent workflow IR" novel enough to be a
moat claim, or is the defensibility elsewhere?

## Prior art found

| System | What it is | Overlap with AW-IR |
|---|---|---|
| **RO / Reliable Orchestration** (DSN'26, saurbabhjha.one) | Stored-program runtime for LLM workflows: typed program exists *before* execution; control/state nodes deterministic, generative goal nodes = LLM oracle calls bounded by instruct–validate–repair; claims orchestration correctness independent of LLM behavior | **High conceptual overlap** — this is essentially AW-IR's thesis (explicit workflow def, §10a). Differentiator: RO targets correctness/reliability of orchestration; no grammar-constrained decode artifacts, no KV-prefix planning, no per-runtime mask compilation |
| **ALAS** (arXiv 2511.03094, 2505.12501) | Canonical workflow IR mapping to Amazon States Language / Argo Workflows; versioned execution log; localized repair | Medium — IR exists but targets batch scheduling workflows, not agentic tool-call loops; no decode-level integration |
| **CompileAgent** (github yuer-dsl/compileagent) | Route → IR → deterministic executor; tool-call consistency + safety constraints at execution | Medium — same shape, unclear maturity/traction |
| **Agentform** (agentform.co) | `.af` HCL-like files → compiler → executable IR | Low-medium — infra-as-code flavored, not agent-loop focused |

## Verdict

**AW-IR as "an IR for agent workflows" is NOT novel.** RO in particular
articulates the same core bet (program-before-execution, LLM as bounded
oracle). Any moat claim phrased as "we invented the agent workflow IR"
is falsifiable and should not appear in investor or hiring material.

**Where defensibility actually lives** (consistent with the moat
register):

1. `schema_artifacts[]` — per-node compiled mask/FSM blobs hashed into
   the artifact. Nobody else ships grammar-compiled artifacts *inside* a
   workflow IR targeting runtime mask backends.
2. KV-prefix planning across workflow nodes — shared-prefix cache
   topology is a function of the IR graph; RO/ALAS don't address decode
   memory at all.
3. Runtime portability — the artifact targets vLLM/SGLang/HF mask
   interfaces (§10a execution contract), not one framework's executor.

**Recommended framing:** "AW-IR is the portable workflow artifact that
carries compiled decode constraints and KV-prefix plans into runtimes" —
not "we invented workflow IRs." Update any pitch language accordingly.

**Risk noted:** RO is recent (DSN'26) and could extend toward
constrained decoding; the window to establish the artifact+runtime
integration lead is now, not later. This reinforces Phase-2 priority.
