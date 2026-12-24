# AgentIR: Grammar-Constrained Inference Compiler for Agent Workflows — Competitor Landscape

**Repository:** `agent-ir`

## Categories
- **Grammar/structured-output engines:** llguidance (Microsoft), XGrammar
  (MLC), Outlines — decode-time masking, single-document scope
- **Server-side schema enforcement:** OpenAI `response_format`,
  vLLM/SGLang guided decoding — enforce output shape, no evidence trail
- **Retry/validate wrappers:** Guardrails, Instructor, Pydantic re-ask —
  post-hoc; cost and latency multiply
- **Agent orchestration:** LangGraph, AutoGen — control flow without
  output-validity guarantees

## Differentiation claim (unverified commercially)
AgentIR's distinct surface: per-position mask *evidence* (`explain`),
portable compiled artifacts (.air) with integrity hash, AW-IR control
flow, table-vs-live mask observability. **No head-to-head win-rate data
yet** — bench evidence is overhead/validity, not task outcomes.

## Source
MASTER_PLAN §2; `benchmarks/mask_compare.py` covers llguidance only —
XGrammar/Outlines comparisons pending.
