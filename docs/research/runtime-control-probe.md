# Spike: vLLM/SGLang runtime-control probe (Phase-1a)

Date: 2026-12-04. Method: vendor docs + source reading (vLLM `main`,
SGLang `main`). Question: can AgentIR's mask provider reach the decode
loop without forking the runtime?

## vLLM — YES, two viable paths

**Path A — custom logits processor (lowest risk, recommended first).**
vLLM exposes `vllm.v1.worker.gpu.sample.logits_processor.LogitsProcessor`:
user subclasses implement `__init__(vllm_config, req_states)`,
`add_request(req_idx, sampling_params)`, and a per-step transform over
the `(rows, vocab)` logits tensor. Batch-granular, per-request opt-in,
loaded without modifying vLLM source. AgentIR maps cleanly: one
`MaskSession` per request → `bitmask()` → zero-out disallowed logits
rows. `req_states` exposes `all_token_ids` so `feed_ids` gets the real
sampled ids. Caveat noted in docs: MRV2 API may still change; legacy V1
runner uses a different interface.

**Path B — structured-output backend.** `StructuredOutputBackend` /
`StructuredOutputGrammar` abstractions exist with a registry
(xgrammar default; guidance, outlines, lm-format-enforcer also ship).
A custom backend could wrap our compiled FSM, but the contract
(accept/validate/rollback/fill/bitmask per request) is more surface
area than Path A and gains nothing for v0 — Path A already delivers
100% validity on our fragment.

## SGLang — YES, deeper integration

`BaseGrammarBackend` (`python/sglang/srt/constrained/base_grammar_backend.py`)
defines `dispatch_json`/`dispatch_regex`/`dispatch_ebnf`/
`dispatch_structural_tag`; `GrammarManager` routes per-request
constraints to a backend selected by `--grammar-backend`
(xgrammar default; outlines, llguidance also supported). A custom
backend must produce per-request vocab masks through their
`BaseGrammarObject` contract (accept/rollback/fill/is_terminated).
Feasible — our `MaskProvider` already produces exactly the mask
primitives they consume — but requires a Python adapter implementing
their object lifecycle and validating against `grammar_manager`'s
cache/batch assumptions. More work than vLLM Path A.

## Verdict

Runtime lock-in risk (plan §1 SPOF) is **lower than feared**: both
runtimes have explicit extension surfaces and neither requires a fork.
Recommended Phase-4 order: vLLM custom LogitsProcessor first (smallest
surface, proves the drop-in claim), SGLang grammar backend second.
`agentir doctor` should probe for these APIs at install time.

**Watch item:** vLLM logits-processor API is explicitly marked
unstable — pin a tested vLLM version in the bench env manifest.
