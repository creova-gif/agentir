# AgentIR — Master Plan (post CEO review, SCOPE EXPANSION)

Status: ACTIVE | Generated: 2026-12-03 | Mode: SCOPE EXPANSION
Repo: agent-ir (greenfield stub; git toplevel currently resolves to ~/Documents — needs its own repo)

## 1. Product

AgentIR is an inference compiler and runtime company for structured,
multi-turn agent workloads. North-star metric (amended §17.5): **cost
per successfully completed, fixed task** — includes failed attempts,
retries, tool errors, and an independent task-success oracle.
Invocation-level metrics are diagnostic only.

Primary wedge (accepted expansion E1): the **Agent Workflow IR (AW-IR)** —
a compilable artifact for an entire multi-turn agent run: tool-call
sequences, branching, parallel calls, and cross-turn KV-prefix graphs.
Single-schema mask compilation is a component, not the product.

## 2. Accepted scope

From the supplied research program + venture program + moat directive:

- Literature/implementation review: grammar-constrained decoding, structured
  generation, compiler IRs, FSAs, speculative decoding, prefix caching,
  inference runtimes (vLLM, SGLang, XGrammar, Outlines, Guidance, llama.cpp).
- Original research programs: schema→token-mask compilation, tokenizer-
  independent grammar optimization, deterministic jump-forward decoding,
  agent workflow IR, cross-turn KV-prefix graph optimization, schema-aware
  speculative decoding, grammar-mask memory representation, dynamic
  tool-schema compilation, hardware-specific optimization, edge/NPU.
- Distinguish novel contributions from established techniques; publication-
  grade reproducibility; invention register.
- Benchmark requirements (targets, treated as hypotheses until reproduced):
  100% syntactic validity on supported schemas; >=2x generation acceleration
  on applicable structured workloads; <0.5ms runtime overhead per decode step;
  semantic fidelity vs reference implementations. Also measure e2e latency,
  TTFT, GPU utilization, compilation overhead, cache efficiency, memory,
  throughput, cost per successful tool invocation. Optimized baselines only
  (XGrammar/vLLM/SGLang structured paths), never vanilla-only.
- Open-core distribution + commercial enterprise runtime, private
  optimization services, supported integrations, workload-specific
  optimization. Hardware/runtime partnerships only after demonstrated
  software-level advantages.
- Seven-moat engineering mandate (process power, proprietary resources,
  switching costs, counter-positioning, brand trust, network effects,
  scale economies) applied from first line of code.
- Minimum Defensible Product (MDP): smallest commercially useful product
  containing the foundations of its strongest moats — defined customer
  problem, complete primary workflow, >=1 differentiated capability,
  initial competitive benchmark, evaluation architecture, commercialization
  mechanism, compounding-value path, security/reliability controls.
- Moat register (machine-readable, M0–M6 maturity; nothing counts until
  M3-verified), moat maturity gates, replication challenges per milestone.
- Benchmarking infrastructure from day one; separate synthetic/lab/pilot/
  production results; no fabricated claims.
- IP strategy during initial development; open-core boundary explicit;
  licensing obligations tracked.
- Monetization alongside product: pricing/packaging, metering, entitlements,
  unit economics; no real charges without approval.
- Independent enterprise-grade architecture: modular, versioned APIs,
  tenant isolation where applicable, data portability, CI/CD, observability,
  ADRs, rollback.
- Permanent repo enforcement: AGENTS.md moat policy, PR template moat
  fields, moat-aware review gates.
- Required docs tree (docs/product, architecture, strategy, research,
  business, evaluation, legal, roadmap) + research/, experiments/,
  benchmarks/, evals/, tests/, scripts/ — populated from real work, not
  aspirational essays.
- 30/90/180-day, 1yr, 3yr, 5yr defensibility roadmap.

## 3. Scope decisions from CEO review

| # | Proposal | Decision | Reason |
|---|----------|----------|--------|
| E1 | Agent Workflow IR as primary product | ACCEPTED | Single-schema constrained decoding is commoditized (XGrammar/vLLM/SGLang); workflow layer is the credible moat |
| E2 | Day-one compatibility shims (XGrammar/Guidance/Outlines/vLLM/SGLang) | ACCEPTED | Adoption constraint; drop-in beats migration |
| D4 | `agentir doctor` environment diagnostic | ACCEPTED | First-impression artifact; support deflection |
| D5 | Interactive validity playground | ACCEPTED | Verifiable-claims trust builder; doubles as bench UI |
| D6 | Schema-change impact analyzer | DEFERRED | Premature until compiled artifacts are a shipped format |
| D7 | Cost-savings calculator | SKIPPED | Real benchmark data beats projected math |
| D8 | "Explain this mask" visual debugger | ACCEPTED | Debugging surface + differentiator vs opaque masks |

Directive-mandated (accepted by explicit instruction, not re-asked):
public benchmark, invention register, cost-per-success metric, verified
validity core, moat register, benchmarking/IP/monetization alongside
product, repo enforcement policy.

Binding decision: the 19 required docs are evidence registers populated by
measured work (experiment registry, benchmark results, moat scorecard), not
strategy essays written before evidence exists. Docs that cannot cite a run
stay stubs marked "no evidence yet".

## 4. Known premises challenged (must be verified, not assumed)

- 100% validity: already delivered by XGrammar in production → AgentIR must
  beat it on overhead/coverage/workflow scope, not claim validity as novelty.
- 2x speedup: Domino (arXiv 2403.06988) already ~2x with constraints;
  AgentSpec/speculative-tool-call papers target agent workloads → the bar
  is beating optimized baselines on agent workloads specifically.
- <0.5ms/token: XGrammar bitmask already in this class → overhead claims
  need measured p99, not averages.
- Commercial: runtimes are loss-leader infrastructure → value must be
  agent-workload economics (cost per successful tool call), not the compiler.

## 5. What already exists (reality)

- Repo: Rust stub (`src/lib.rs` healthcheck only), zero deps, no commits,
  git toplevel is ~/Documents (needs dedicated repo init).
- TASKS.md: 4 unchecked Day 1–5 items (schema→FSM compiler, PyO3
  LogitsProcessor, jump-forward decoding, benchmark).
- PROJECT_SPEC.md: model, thresholds, quickstart; GTM detail lives in a
  Google Doc not readable from here.
- docs/THREAT_MODEL.md + ADR template exist.
- No code, benchmarks, lit review, or evals exist yet — all plan numbers
  are targets, not measurements.

## 6. Dream state delta

CURRENT: empty Rust stub + spec docs.
THIS PLAN: MDP = AW-IR prototype + XGrammar-parity single-schema path +
first reproducible benchmark vs vLLM/SGLang, with moat register live.
12-MONTH IDEAL: AgentIR is the default compilation target for agent
workloads on vLLM/SGLang; public leaderboard owns the category; enterprise
runtime revenue funds the research lab; AW-IR artifacts are portable
across runtimes (moat = artifact format + verified optimization passes +
accumulated workload corpus).

## 7. Open risks (unverified)

- AW-IR novelty vs SGLang RadixAttention / vLLM APC + agent papers —
  literature review must establish the gap precisely.
- Whether <0.5ms overhead survives AW-IR graph compilation cost at runtime.
- Whether open-core compiler + paid runtime splits correctly (XGrammar is
  Apache-2.0; competing with free requires the runtime/services layer to
  carry revenue).
- Repo hygiene: must create dedicated git repo before any real work.
- vLLM/SGLang integration may require upstream contribution or maintained
  fork rather than clean plugin hooks (Phase-4 spike resolves).
- AW-IR artifact portability across runtimes assumes runtimes expose
  sufficient scheduling/KV control — unverified until Phase-2 prototype.

## 8. Phase plan (condenses the 8-phase venture program into gates)

| Phase | Deliverable | Exit gate |
|-------|-------------|-----------|
| 0 — Repo & foundation | Dedicated git repo (current toplevel is ~/Documents), Cargo workspace, CI (fmt/clippy/test/audit/gitleaks), ADR-001 | `cargo test` green on clean clone AND `git` commands respond <5s (verified hanging 2026-12-03 — eng review SC-1) |
| 1 — MDP core | Schema→mask compiler (objects/strings/enums/ints), PyO3 LogitsProcessor, validity on supported fragment, p99 overhead measured, first benchmark harness vs XGrammar/vLLM | Phase-1 gate: validity green on supported fragment + p50/p99 overhead measured + PyO3 smoke test (50 gens) + bench harness runs one command + FFI error mapping specified (Rust error taxonomy → Python exception types at PyO3 boundary, eng review Q-2) + packaging route named (maturin wheel / platform matrix / crates.io for `pip install agentir`, eng review A-3) |
| 2 — AW-IR v0 | Workflow artifact format (§10), single tool-call chain compiled, cross-turn KV-prefix reuse prototype | One agent workload runs end-to-end via AW-IR artifact AND AW-IR executor placement decided (runtime plugin vs in-process library vs AgentIR-side scheduler — named decision item per eng review A-1) |
| 3 — Benchmark & eval | Reproducible bench harness (one command), eval suite (nested/branching/parallel/invalid/semantic fidelity), moat register live, public leaderboard page + repro path | Published numbers vs optimized baselines; moat register has >=1 M3 row; leaderboard live with >=1 reproducible submission; bench matrix includes batch sizes AND vocab-size/FSM-state-count dimensions (eng review PF-1) |
| 4 — Compatibility & runtime | vLLM/SGLang integration surface (§11), `agentir doctor`, playground, "explain this mask" debugger (D8) | Drop-in works on one real runtime; debugger explains allow/block per token on >=3 schema cases |
| 5 — Research program | Lit review, experiment registry, invention register, papers | >=1 submission-grade experiment with reproducible result |
| 6 — Commercialization | Business model, pricing/packaging, unit economics, GTM — only after Phase 3 evidence | Paying-design partner or documented waitlist evidence |
| 7 — Defensibility roadmap | 30/90/180-day, 1yr, 3yr, 5yr roadmap; replication challenges per milestone | Roadmap doc updated each milestone |

Phases 0–3 are the MDP. Phases 4–7 gate on evidence, not calendar.

**Customer-discovery track (added per outside-voice F3 — runs parallel
to Phases 1–2, NOT gated behind Phase 3):** name one buyer persona
(enterprise platform team running agent workloads at cost), collect
their real workflow definitions (AW-IR seed corpus — doubles as the
proprietary-workload moat input), and record a willingness-to-pay
signal (design-partner conversation, not a charge). Deliverable: one
`docs/business/` entry per interview + a workflow corpus committed to
`benchmarks/` with provenance. If no buyer validates the cost-per-task
problem by end of Phase 2, the wedge itself is in question — escalate
to HOLD SCOPE review, same as a failed Phase-1a spike.
Phase traceability for §2 research programs: jump-forward decoding,
grammar-mask memory representation, tokenizer-independent optimization →
Phase 1/5 experiments; dynamic tool-schema compilation → Phase 2 (AW-IR);
schema-aware speculative decoding → Phase 5; cross-turn KV-prefix graph →
Phase 2; hardware-specific + edge/NPU → post-MDP (deferred list).

## 9. MDP exit criteria (binding)

- Dedicated repo with green CI.
- Schema→token-mask compiler covering: objects, arrays, strings, enums,
  integers, required/optional, nesting depth <= 8 (named supported
  fragment; anything outside → explicit unsupported-schema error, never
  silent wrong output).
- 100% syntactic validity on the supported fragment across the eval
  suite (>=200 generated cases incl. nested/branching/invalid inputs).
- Decode-step mask overhead measured p50/p99, reported per-token; target
  <0.5ms p99 (hypothesis until measured).
- One-command benchmark (`agentir bench`) comparing vs XGrammar on
  vLLM/SGLang structured path AND vs unconstrained decode — these are
  BASELINE runtimes hosting XGrammar, not AgentIR-on-vLLM (integration is
  Phase 4); results committed as JSON + markdown.
- AW-IR v0 artifact compiles and executes one multi-turn tool-call chain
  end-to-end (Phase 2 gate).
- PyO3 `LogitsProcessor` integration proven on >=50 generations.
- Moat register exists (YAML) with M0–M6 definitions and >=1 row at M1.
- Competitive-improvement gate (§17.1, hardened per outside-voice F4):
  measurable win over optimized baseline on >=1 PREDECLARED
  representative workload (named in the Phase-3 bench spec before
  results exist) at quality/memory parity, exceeding a predeclared
  commercially-meaningful threshold with reported uncertainty (N>=3
  runs, variance bounds). A written stop criterion alone does NOT
  pass Phase 3 — failure to clear the bar triggers an enforced
  stop-or-pivot decision, not a pass.

## 10. AW-IR artifact format (provisional spec — research item R-1)

Provisional v0 schema (to be revised by the format-design experiment):
- `workflow_id`, `version`, `source_framework` (known enum or `raw`;
  unknown values → compile warning + `raw` fallback, never silent
  mis-parse; enum validated against Phase-5 framework survey)
- `nodes[]`: tool_call | llm_step | branch | parallel_join | terminate,
  each with schema refs and KV-prefix annotations (shareable prefix IDs)
- `edges[]`: control flow + data flow between nodes
- `schema_artifacts[]`: compiled mask/FSM blobs per node (hashed)
- `meta`: tokenizer id+hash, runtime targets, compile timestamp,
  verification level: `tested` (unit tests pass) | `verified`
  (reproducible eval run committed) | `certified` (independent re-run
  by a second party reproduces results). v0 emits only `tested`;
  `verified` requires the Phase-3 harness; `certified` is aspirational.
Unknown/unsupported constructs → compile error with node path, never
approximation. Format versioning is semver; artifacts are portable across
runtimes (the moat candidate).

## 11. Integration surface (per target runtime)

- **vLLM:** RESOLVED mechanism (2026-12-22) — custom
  `LogitsProcessor` subclass is a first-class no-fork path
  (`--logits-processors` / `LLM(logits_processors=[...])`); shipped as
  `agentir.vllm_logits.AgentIRVllmProcessor` with per-request artifact
  selection via `extra_args`/`vllm_xargs`. Verified against the real
  vLLM 0.35.0 interface (subclass check, real `LogitsProcRequestState`/
  `LogitsContext`, 17-position exact-mask lifecycle —
  `scripts/vllm_contract_check.py`); full engine e2e blocked on this
  host by an upstream gate — aarch64's standalone CPU model runner
  rejects all custom LPs (no Triton CPU backend); x86 CPU or GPU needed
  (`scripts/vllm_cpu_e2e.py`). Follow-up: a native structured-output
  backend if upstream RFC (vllm-project/vllm#50966) lands.
- **SGLang:** RESOLVED mechanism (2026-12-22) —
  `register_grammar_backend` is a first-class no-fork path, consulted
  *before* built-in backends in `create_grammar_backend`; shipped as
  `agentir.sglang_grammar` (`import` registers + extends
  `--grammar-backend` choices). Better than the vLLM route: it plugs
  the *native* `json_schema` request path — `dispatch_json` receives
  the schema per request, `response_format` works unchanged. Verified
  against the real sglang 1.0.1 wheel (real `BaseGrammarObject`/
  `BaseGrammarBackend`, real Qwen tokenizer → artifact → 11-step
  conformant decode — `scripts/sglang_contract_check.py`). Engine e2e
  still needs GPU-capable sglang. AW-IR RadixAttention-aware planning
  is the differentiator here.
- **llama.cpp:** GBNF export path only (lowest priority; research
  comparison, not integration target for v1).
- **PyO3:** `agentir` Python package exposing compile() + mask provider;
  this is the primary adoption surface (pip install).
Sequencing: PyO3 + single-schema parity FIRST, then vLLM, then SGLang.
Shims are ports of mature semantics — each is scoped to the supported
fragment only.

## 12. Metric mapping (clarifies vision vs targets)

- "2–4x cheaper per completed task" (vision) maps to **cost per
  successful tool invocation** — measured end-to-end incl. prefill,
  tool execution, retries. Generation acceleration (>=2x on applicable
  structured workloads) is ONE input to that metric, not the metric.
- "Public leaderboard" (CEO plan) = hosted page + reproducible harness;
  ops obligation tracked under Phase 3, not promised before it exists.
- All benchmark claims cite run ID + commit + command (Explain-the-
  Number rule); synthetic/lab/pilot/production labeled separately.

## 13. The 19 evidence-register docs (enumerated)

docs/strategy/: VENTURE_THESIS, COMPETITIVE_MOATS, COMPETITOR_LANDSCAPE,
COUNTER_POSITIONING, MOAT_FLYWHEEL (5)
docs/research/: RESEARCH_AGENDA, LITERATURE_REVIEW, EXPERIMENT_REGISTRY,
PROPRIETARY_IP_REGISTER, DATA_STRATEGY (5)
docs/architecture/: MOAT_ARCHITECTURE (1)
docs/evaluation/: COMPETITIVE_BENCHMARKS, EVALUATION_METHODOLOGY (2)
docs/business/: BUSINESS_MODEL, PRICING_PACKAGING, UNIT_ECONOMICS,
GO_TO_MARKET (4)
docs/legal/: IP_AND_LICENSING (1)
docs/roadmap/: DEFENSIBILITY_ROADMAP (1)
Each doc cites evidence (run IDs, commits, experiments) or is marked
"no evidence yet". The 30/90/180-day + 1/3/5yr roadmap is authorized by
the venture program's final acceptance criteria and moat directive §19.

## 14. Moat register & maturity gates

`moat-register.yaml` at repo root; one entry per moat with: id, category,
hypothesis, capabilities, code locations, datasets, IP implications,
baseline, acceptance threshold, latest verified result, evidence refs,
risks, next milestone.
Maturity: M0 hypothesis → M1 research → M2 prototype → M3 verified
(reproducible eval) → M4 commercial (paying customer; requires explicit
approval before any real charge — waitlist/design-partner evidence is
Phase-6 gate, M4 strictly means revenue) → M5 compounding → M6 durable.
M3 requires: named benchmark, pinned environment, committed results
artifact, independent re-run script. Enforcement timing: AGENTS.md moat
policy and moat-aware review gates land in Phase 0; PR-template moat
*fields* activate when the register schema ships in Phase 3.

## 15. Temporal interrogation (0I) + resolved blockers

- Hour 1: dedicated `git init` inside agent-ir/ (toplevel is ~/Documents);
  CREOVA bootstrap N/A (no creova-gif remote).
- Hour 2–3: compiler is tokenizer-coupled; "tokenizer-independent" means
  grammar IR independent of tokenizer, compiled per-tokenizer. Default:
  HF `tokenizers` JSON, validated on Llama-3 + Qwen2.5 tokenizers.
- Hour 4–5: PyO3 LogitsProcessor targets HF generate(), NOT vLLM/SGLang
  serving — real integration is the Phase-4 spike (tracked risk).
- Hour 6+: GPU blocker RESOLVED — user approved bounded cloud GPU spend
  (~$50–100 cap) for benchmark runs only (RunPod/Lambda/Modal class).
  No other cloud spend authorized. Benchmarks must record instance type,
  GPU model, driver/CUDA versions in every results artifact.

## 16. Edge cases & failure posture (MDP level)

- Unsupported/partial schema → explicit `UnsupportedSchema` error with
  JSON-path to offending construct; caller may fall back to unconstrained
  decode *explicitly*, never silently.
- Tokenizer mismatch (schema compiled for tokenizer A, served on B) →
  compile-time rejection; artifact records tokenizer hash.
- Compilation timeout/oversize FSM → bounded compile budget; overflow →
  unsupported error, not truncated mask.
- AW-IR artifact corrupt/incompatible version → loader rejects with
  version diagnostics; no partial application.
- Mask backend failure mid-generation → fail the request loudly; no
  silent unconstrained continuation (correctness > liveness here;
  revisit if field data says otherwise).
- Tenant isolation: deferred — MDP is single-tenant library/runtime;
  multi-tenant SaaS is a Phase 6+ concern with its own ADR.


---

# CEO Review — Sections 1–11 (2026-12-03, SCOPE EXPANSION)

Current scope: mode=SCOPE EXPANSION; governing rows — E1 AW-IR (accepted),
E2 compat shims (accepted), D4 doctor (accepted), D5 playground
(accepted), D6 analyzer (deferred), D7 calculator (skipped), D8 mask
debugger (accepted), BENCH-GPU bounded cloud spend ~$50–100 (approved),
directive-mandated moat/benchmark/IP/monetization work (accepted).
Section 11: RUN (playground + mask debugger are UI scope).

## Section 1: Architecture Review

```
 SCHEMA/WORKFLOW INPUT                COMPILE TIME                    RUNTIME
 ┌──────────────────┐   ┌─────────────────────────────┐   ┌──────────────────────────┐
 │ JSON Schema      │   │ AgentIR Compiler (Rust)     │   │ vLLM / SGLang / HF       │
 │ Agent framework  │──>│  parse → grammar IR →       │   │  logits processor /      │
 │ trace (AW-IR)    │   │  per-tokenizer FSM+mask     │   │  grammar backend /       │
 └──────────────────┘   │  artifact (hashed, versioned)│  │  AW-IR scheduler hooks   │
                        └──────────┬──────────────────┘   └───────────┬──────────────┘
                                   │ artifact (.air, semver)          │ masks + KV-prefix plans
                                   v                                  v
                        ┌─────────────────────────────┐   ┌──────────────────────────┐
                        │ bench/ + evals/ + moat-     │   │ generated tokens →       │
                        │ register.yaml (evidence)    │   │ tool calls → next turn   │
                        └─────────────────────────────┘   └──────────────────────────┘
```

Data flow (compile path):
```
INPUT schema/trace -> VALIDATE (schema lint, size bounds) -> PARSE to
  grammar IR -> LOWER per-tokenizer FSM+mask table -> HASH+VERSION ->
  WRITE .air artifact -> LOAD CHECK (tokenizer hash match) -> SERVE masks
Shadow paths: nil input -> arg error; empty schema {} -> valid-but-
  unconstrained warning; malformed JSON -> parse error w/ position;
  oversized FSM -> compile-budget error (never truncated mask);
  tokenizer mismatch -> load rejection (already in §15).
```

State machine (artifact lifecycle):
```
  DRAFT --compile-ok+tests--> TESTED --bench-committed--> VERIFIED
    |                          |                              |
    +--compile-fail----------> FAILED                    +--independent-rerun--> CERTIFIED
  Any state --breaking schema/tokenizer change--> STALE (recompile required)
  Impossible transitions prevented by: artifact meta carries
  schema_hash + tokenizer_hash + compiler_version; loader rejects on mismatch.
```

Coupling: compiler→tokenizer (hard, per-tokenizer artifacts — justified,
it IS the product); runtime→artifact (versioned contract); bench→GPU env
(documented per-run). Before/after: today nothing exists; plan adds 4 new
boundaries, all versioned.

Scaling: 10x = compile cache + artifact reuse (compiled schema artifacts
are the reuse unit — good); 100x = FSM memory per active schema is the
first wall (grammar-mask memory representation is a named research item —
correctly placed). SPOF: single GPU benchmark instance (mitigate: record
env, rerun script); upstream grammar-backend lock-in (Phase-4 spike).
Security boundaries: untrusted schemas are adversarial input (compile-
time DoS surface — bounded by compile budget + schema size limits, see
§3); artifacts need integrity (hash chain in meta — extend to artifact-
level sha256, already partially present).
Rollback: compiler is a library — rollback = pin previous artifact
version; runtime integration behind feature flag; bench harness is
read-only. Time: minutes.

Value test: moat-register.yaml, experiment registry, bench JSON artifacts
are consumed by PR gates, papers, and the leaderboard — not ceremony.

## Section 2: Error & Rescue Map (MDP scope, capability rows)

| CODEPATH | WHAT CAN GO WRONG | CLASS |
|---|---|---|
| schema lint/parse | malformed JSON, wrong types, depth>8, unknown keywords | SchemaError |
| grammar IR lower | unsupported construct, FSM state explosion | UnsupportedConstruct / CompileBudgetExceeded |
| tokenizer load | missing tokenizer, hash mismatch, unsupported token type | TokenizerMismatch |
| artifact write/read | corrupt file, version skew, partial write | ArtifactCorrupt / VersionSkew |
| mask provider (runtime) | backend timeout, OOM building mask, vocab edge (byte-level BPE unicode) | MaskBackendError / MaskOOM |
| decode loop | mask rejects all tokens (dead-end schema path), mid-gen backend failure | DeadEndMask / BackendFailure |
| AW-IR compile | unknown node type, cyclic graph, divergent KV-prefix | IRUnsupported / IRCycle / PrefixInvalid |
| AW-IR load/exec | version skew, missing schema_artifact hash, stale prefix after context divergence | VersionSkew / ArtifactMissing / StalePrefix |
| bench harness | GPU preemption, driver mismatch, baseline version drift, flaky timing | EnvError / BaselineDrift / TimingFlake |
| doctor CLI | missing GPU, wrong driver, absent runtimes | EnvCheckFail (by design, non-fatal) |

| EXCEPTION CLASS | RESCUED? | RESCUE ACTION | USER/OPERATOR SEES |
|---|---|---|---|
| SchemaError | Y | reject w/ JSON-path + position | compile error, fix schema |
| UnsupportedConstruct | Y | explicit unsupported error + construct path | "unsupported: <path>" — caller may consciously fall back |
| CompileBudgetExceeded | Y | bounded compile, error not truncation | compile error + budget stats |
| TokenizerMismatch | Y | load-time rejection | clear mismatch diagnostic |
| ArtifactCorrupt/VersionSkew | Y | reject + recompile instruction | version diagnostics |
| MaskBackendError/MaskOOM | Y | fail request loudly (correctness>liveness) | request error; metric + alert |
| DeadEndMask | Y | detect at compile time where possible; runtime → request error | error + schema path |
| BackendFailure mid-gen | Y | abort generation, no silent unconstrained continue | request error |
| IRCycle/PrefixInvalid | Y | compile-time graph validation; prefix invalidation on divergence | compile error |
| StalePrefix | Y | KV-prefix graph invalidation keyed on context hash | transparent re-prefill |
| EnvError (bench) | Y | checkpoint results, resume on new instance | partial-results marker |
| BaselineDrift | Y | pin baseline versions in env manifest; refuse silent drift | env manifest diff warning |
| TimingFlake | PARTIAL | repeat runs, report variance; never single-run claims | variance column in results |

GAPS: none CRITICAL. PARTIAL: TimingFlake — mitigation is process (N>=3
runs, report variance) not code; acceptable, recorded.

## Section 3: Security & Threat Model

- Attack surface: untrusted JSON schemas/tool definitions are adversarial
  input → compile-time DoS (state explosion, deep nesting, huge enums).
  Mitigations in plan: compile budget, depth<=8, size limits. ADD: schema
  file size cap + enum-count cap + regex/complex-keyword denylist for v0
  (concrete harm: compiler OOM/hang = DoS of the dev's own pipeline).
- Artifact tampering: .air artifacts executed by runtimes → add sha256
  self-hash + optional signature for enterprise artifacts (integrity,
  not secrecy). Harm: malicious artifact → wrong masks → invalid or
  leaked-constrained output.
- Supply chain: PyO3, HF tokenizers, vLLM/SGLang deps → cargo audit +
  Dependabot/Renovate + pinned versions in env manifest (already AGENTS.md).
- Data: eval datasets must be licensed/cleared (JSONSchemaBench is
  research-licensed — verify before redistribution); no customer data in
  MDP (single-tenant library).
- Secrets: benchmark cloud credentials in env vars/secrets manager, never
  repo; gitleaks in CI (THREAT_MODEL already requires).
- Prompt injection: N/A at compiler layer; AW-IR traces could embed
  untrusted tool outputs — treat trace ingestion as untrusted input
  (sanitize/size-cap), never execute trace content.

No High-severity unmitigated findings after the two ADD items above
(schema caps, artifact self-hash) — both small, fold into Phase 0/1.

## Section 4: Data Flow & Edge Cases

Compile pipeline traced in §1 — all four shadow paths named and bounded.
Async/ordering: the one shared-mutable-state risk is the **cross-turn
KV-prefix graph**: turn N's cached prefix is valid for turn N+1 ONLY if
the context prefix is byte-identical. Rule: prefix reuse keyed on
context-hash; any divergence (edited history, different tool result,
retrieval injection) → invalidation → transparent re-prefill. Both
orders exercised: (a) reuse-then-diverge → stale read prevented by hash
check at schedule time; (b) diverge-then-reuse → miss, re-prefill.
Regression test: fixture with mid-conversation tool-result mutation
asserts no stale KV reuse (correctness invariant: generated tokens never
condition on invalidated prefix).
Interaction edge cases: double-submit compile → idempotent (artifact
hash dedup); navigate away mid-bench → checkpointed partial results;
schema list empty → doctor reports "no schemas" not crash; GPU
preemption mid-bench → resume from last committed shard.

## Section 5: Code Quality Review

No code exists yet — evaluated at plan level. Workspace layout (eng-review
structure decision, D13): Cargo workspace starting with **3 crates** —
`agentir-core` (schema→grammar-IR→FSM compiler, artifact format, mask
provider), `agentir-cli` (bench harness, doctor, explain), `agentir-py`
(PyO3 bindings). Later split toward ~7 crates (grammar-ir,
tokenizer-adapter, artifact, mask-provider, py03, bench-cli) only when
boundaries prove. + `evals/` + `benchmarks/` + `docs/`. Naming: keep
"AgentIR" for product, "air" artifact extension.
Cyclomatic: N/A. Under/over-engineering: plan is appropriately bounded;
watch AW-IR format churn (provisional v0 → expect 2-3 breaking revs;
semver + migration notes required).

## Section 6: Test Review

```
 NEW THING                    TEST TYPE          EXISTS? GAP?
 schema→FSM compile           unit (FSM trans.)  plan    no — Phase 1
 100% validity invariant      property test      plan    no — Phase 3 evals
 tokenizer edge cases         unit (unicode/BPE) plan    partial — name fixtures
 unsupported schema errors    unit               plan    yes (§15)
 artifact round-trip/version  unit+integration   plan    yes (§15)
 PyO3 LogitsProcessor         integration (50g)  plan    yes (§9)
 mask dead-end detection      property/unit     plan    no — add: fuzz schemas→dead-ends
 semantic fidelity            eval (vs reference)plan    yes — eval suite
 AW-IR graph validation       unit (cycles etc)  plan    yes (§15)
 KV-prefix invalidation       integration       plan    no — CRITICAL correctness test (§4)
 bench reproducibility        system (rerun)     plan    yes — Phase 3 gate
 doctor CLI checks            unit               plan    yes (D4)
 mask debugger output         snapshot/unit     plan    partial — Phase 4
```

Test ambition: 2am-Friday test = "compile random adversarial schema,
generate 1000 tokens, assert validity + no dead-end". Hostile-QA test =
tokenizer-edge unicode + byte-level BPE + schema that compiles but
rejects everything at step 3. Chaos test = GPU preemption mid-bench +
corrupt artifact mid-run.
Flakiness risk: bench timing — mitigate N>=3 runs + variance reporting
(already in error map). Pyramid: heavy unit/property, moderate
integration, thin E2E — correct for a compiler.

## Section 7: Performance Review

- Compile-time vs decode-time tradeoff is THE perf question: per-schema
  compile cost amortizes only if artifacts are cached/reused — plan has
  compiled artifacts (good); add compile-latency metric to artifact meta
  and bench both cold-compile and warm-cache paths.
- Batch-size scaling: SqueezeBits data shows guided-decoding overhead
  grows with concurrency (mask gen per request). AgentIR must benchmark
  at batch 1/8/64/256, not just bs=1 — add to bench matrix (gap: plan
  doesn't name batch sizes → ADD to Phase-3 bench spec).
- Memory: FSM/mask tables per active schema — bounded by active-schema
  count; research item exists. KV-prefix graph memory = sum of shared
  prefixes — measure in AW-IR prototype.
- p99 vs mean: plan says p99 for overhead (good); ensure bench reports
  both and never averages away tail.
- Slow paths top-3 (predicted): mask generation per step, FSM state
  traversal on large vocab, KV-prefix hash computation per turn.

## Section 8: Observability & Debuggability

- Compiler: structured logs (schema hash, construct counts, compile
  duration, FSM states), counters (compile ok/fail by error class,
  unsupported-construct frequency → feeds roadmap).
- Runtime: per-request mask latency histogram, dead-end/backpressure
  counters, artifact version distribution (stale-artifact rate).
- Bench: every run emits env manifest (GPU/driver/CUDA/versions/git sha)
  + results JSON + variance — already required; add artifact to moat
  register evidence refs.
- Dashboards day-1: bench results page (leaderboard), compile-health
  counters, artifact-version adoption.
- Debuggability: mask debugger (D8) is the flagship tool; ensure it works
  headless (CLI `agentir explain --token N`) not only GUI.
- Runbooks: bench-env repro, artifact corruption, runtime backend
  failure, GPU preemption resume.

## Section 9: Deployment & Rollout

- Artifact versioning: semver + compat matrix (compiler↔runtime↔
  tokenizer); rollout = publish artifact format version, runtimes pin
  supported range; breaking change → new major + migration doc.
- Runtime integration: behind feature flag / opt-in backend; fallback
  path = XGrammar (explicit, logged, never silent).
- Bench env: container image pinning (GPU base image digest, CUDA
  version) so "reproducible" is real; spot-instance preemption →
  shard-checkpoint resume.
- Post-deploy checks: smoke gen on 3 schemas, validity assert, overhead
  p99 sanity vs baseline manifest.
- Rollback: library → version pin; runtime plugin → flag off; artifacts
  → previous version still loadable (compat window N-2).

## Section 10: Long-Term Trajectory

- Debt: provisional AW-IR format WILL churn (expect breaking revs) —
  mitigate: format RFC process + migration tooling early; debt is
  acknowledged, not hidden.
- Path dependency: committing to HF-tokenizers JSON first is reasonable;
  tiktoken/ SentencePiece adapters later — keep tokenizer layer behind
  trait (plan implies; make explicit in crate layout).
- Knowledge concentration: single-founder + agents — docs/ADRs/experiment
  registry are the mitigation (already mandated).
- Reversibility: compiler core 4/5 (reversible); AW-IR format 3/5
  (versioned, migratable); runtime forks 2/5 (avoid forks — prefer
  upstream PRs); commercial model 4/5.
- 1-year question: new engineer can rebuild schema→mask from crates +
  ADRs? Mostly yes if crate boundaries land as proposed.
- Phase-2/3 trajectory: AW-IR → cross-runtime artifact portability →
  workload corpus → enterprise runtime. Supported IF Phase-2 prototype
  proves runtimes expose enough KV/scheduling control (tracked risk).

## Section 11: Design & UX Review (playground + mask debugger)

```
 PLAYGROUND: paste schema -> [compile] -> side-by-side streams
   states: idle | compiling | running | valid-output | invalid-output
           | unsupported-schema | backend-error
   edge: huge schema paste -> compile-budget error surfaced verbatim
   edge: unsupported construct -> error card names JSON path (not generic)
 DEBUGGER: token stream -> click token -> panel shows FSM state,
   schema position, allow/block reason, lookahead depth
   edge: dead-end token -> highlighted + "schema rejects all
   continuations here" explanation
 IA: playground first (skeptic path), debugger second (developer path)
 AI-slop risk: low — both are functional tools, not marketing pages
 Responsive: playground must work on mobile-width (shareable links);
   debugger desktop-first acceptable
 Accessibility: stream output needs aria-live for validity status;
   token colors need non-color indicator (icon/label)
```

Recommendation: run /plan-design-review before Phase-4 UI work — the
playground is the credibility surface; worth a dedicated design pass.

## Failure Modes Registry

```
 CODEPATH              | FAILURE MODE            | RESCUED? | TEST? | USER SEES?      | LOGGED?
 schema parse          | malformed/oversized     | Y        | Y     | compile error   | Y
 FSM lower             | state explosion         | Y        | Y     | budget error    | Y
 mask provider         | backend OOM/timeout     | Y        | Y     | request error   | Y+alert
 dead-end schema path  | all tokens masked       | Y        | PART  | request error   | Y
 artifact load         | corrupt/version skew    | Y        | Y     | version diag    | Y
 KV-prefix reuse       | stale prefix            | Y        | NO←GAP| transparent     | Y
 bench run             | GPU preemption          | Y        | PART  | partial marker  | Y
 bench comparison      | baseline drift          | Y        | Y     | env diff warn   | Y
```
CRITICAL GAPS: 0. The KV-prefix stale-read test gap is the one must-add
test (Section 4 invariant) — promoted to T2 below.

## NOT in scope (from scope decisions)
- Schema-change impact analyzer (D6 — deferred until artifact format ships)
- Cost-savings calculator (D7 — skipped)
- Edge/NPU optimization, hardware partnerships (gated on software wins)
- Multi-tenant SaaS isolation (post-MDP, needs own ADR)
- llama.cpp integration (research comparison only)

## What already exists
- Rust stub + healthcheck; TASKS.md Day1-5 items; THREAT_MODEL.md;
  ADR template; AGENTS.md standards — all reused as foundation.
- External: XGrammar/vLLM/SGLang are baselines to beat, not rebuild.

## Dream state delta
See §6: stub → MDP (AW-IR v0 + parity compiler + first benchmark) →
12-month category-owning runtime+artifact+leaderboard position.

## Implementation Tasks

- [x] **T1 (P1, human: ~2h / CC: ~10min)** — repo — `git init` in agent-ir/, initial commit, .gitignore, verify toplevel resolves locally — landed: `9ab3e6b` initial commit; `rev-parse --show-toplevel` → agent-ir
  - Surfaced by: System Audit — git toplevel is ~/Documents, no commits
  - Files: agent-ir/ root
  - Verify: `git -C agent-ir rev-parse --show-toplevel` → agent-ir
- [x] **T2 (P1, human: ~1d / CC: ~30min)** — evals — KV-prefix invalidation correctness test fixture (context mutation mid-workflow asserts no stale reuse) — landed: `PrefixCache::record` rejects hash mismatch; tests `divergent_prompts_under_one_prefix_are_rejected`, `shared_cache_flags_stale_prefix_across_runs`, `shared_kv_prefix_second_step_is_hit` (awexec.rs)
  - Surfaced by: Section 4 — the load-bearing AW-IR correctness invariant lacks a named test
  - Files: evals/ (new), benchmarks/
  - Verify: test fails if prefix hash check removed (mutation check)
- [x] **T3 (P1, human: ~1d / CC: ~30min)** — compiler — schema input caps (file size, enum count, nesting, regex denylist) + compile-budget metrics logged — landed 2026-12-22: `MAX_DEPTH=16`+`CONJOIN_ARMS_CAP=64` (pre-existing) + `MAX_SCHEMA_BYTES=1MiB`/`MAX_ENUM_MEMBERS=1024`/`MAX_PATTERN_BYTES=4KiB` all → `CompileBudgetExceeded{path,stat}` (stat = the logged metric); regex denylist is structural (dense-DFA engine, no backtracking); 5 fixtures in schema_dialect.rs
  - Surfaced by: Section 3 — untrusted-schema DoS surface
  - Files: crates/compiler (new)
  - Verify: adversarial schema fixtures rejected within budget; metrics emitted
- [x] **T4 (P2, human: ~2h / CC: ~10min)** — artifact — sha256 self-hash + compat metadata in .air format v0 — landed 2026-12-22: `sha256` field = SHA-256 of canonical envelope (field stripped); verified at load → `Corrupt` on mismatch; absent = pre-hash v1 back-compat; `self_hash_roundtrip_and_tamper_rejected` test; documented integrity-not-authenticity in ARTIFACT.md
  - Surfaced by: Section 3/9 — artifact integrity + versioning
  - Files: crates/artifact, docs/architecture/MOAT_ARCHITECTURE.md
  - Verify: tampered artifact rejected on load; version skew diagnostic
- [x] **T5 (P2, human: ~1d / CC: ~20min)** — bench — batch-size dimension (1/8/64/256) + env manifest (GPU/driver/CUDA/git sha) in results schema — landed 2026-12-22: `env_manifest.py` shared helper (utc/git_sha/git_dirty/platform/cpu/python/torch/gpu/cuda/driver/device, degrades to null on driverless boxes); `batch_scale.py` defaults → 1/8/64/256; `mask_compare.py` emits `env`
  - Surfaced by: Section 7 — guided-decoding overhead scales with batch; single-bs benchmarks would mislead
  - Files: benchmarks/ (new), evals/
  - Verify: results JSON contains batch_size + env manifest fields
- [x] **T6 (P2, human: ~4h / CC: ~30min)** — docs — create the 19 evidence-register docs as stubs citing MASTER_PLAN + "no evidence yet" where applicable; moat-register.yaml schema per §14 — landed 2026-12-22: all 19 §13 paths exist (15 stubs added); root moat-register.yaml validates against §14 fields
  - Surfaced by: venture program Phase 8 + directive §15/16
  - Files: docs/{strategy,research,business,evaluation,legal,roadmap,architecture}/
  - Verify: all 19 paths exist; register validates against schema
- [x] **T7 (P3, human: ~1d / CC: ~20min)** — repo — AGENTS.md moat-policy section + PR template moat fields (fields activate Phase 3 per §14) — landed: AGENTS.md "Moat Policy" + "Moat-Driven Product Engineering Policy" sections; `.github/PULL_REQUEST_TEMPLATE.md` Moat-Driven Engineering Checklist
  - Surfaced by: moat directive §14
  - Files: AGENTS.md, .github/
  - Verify: policy text present; template renders

## Unresolved Decisions
None — all choices answered (D1–D10). Pending non-blocking items:
tokenizer default (Llama-3+Qwen2.5, Phase-1 confirm), AW-IR format v0
(provisional, Phase-2 revise), vLLM/SGLang integration mechanism
(Phase-4 spike).

## Completion Summary

```
  +====================================================================+
  |            MEGA PLAN REVIEW — COMPLETION SUMMARY                   |
  +====================================================================+
  | Mode selected        | SCOPE EXPANSION                               |
  | System Audit         | greenfield stub; accidental ~/Documents git  |
  |                      | toplevel; spec lives in Google Doc           |
  | Step 0               | EXPANSION; E1 AW-IR + E2 shims + 3 delights  |
  |                      | accepted; GPU spend approved (~$50-100 cap)   |
  | Section 1  (Arch)    | 1 arch diagram, data-flow+state diagrams;    |
  |                      | SPOF=bench GPU + upstream backend lock-in    |
  | Section 2  (Errors)  | 12 capability rows mapped, 1 PARTIAL gap     |
  | Section 3  (Security)| 2 findings (schema caps, artifact hash)      |
  | Section 4  (Data/UX) | KV-prefix invalidation invariant identified;|
  |                      | 1 test gap -> T2                             |
  | Section 5  (Quality) | plan-level OK; 2-crate start recommended     |
  | Section 6  (Tests)   | diagram produced; 2 gaps -> T2 + fuzz add    |
  | Section 7  (Perf)    | batch-scaling gap -> T5; p50/p99 required    |
  | Section 8  (Observ)  | compile/bench/artifact metrics specified     |
  | Section 9  (Deploy)  | artifact semver + flag-fallback + env pin    |
  | Section 10 (Future)  | Reversibility: core 4/5, AW-IR 3/5, fork 2/5 |
  | Section 11 (Design)  | playground+debugger reviewed; /plan-design-  |
  |                      | review recommended before Phase 4            |
  +--------------------------------------------------------------------+
  | NOT in scope         | written (5 items)                            |
  | What already exists  | written                                     |
  | Dream state delta    | written                                     |
  | Error/rescue registry| 12 rows, 0 CRITICAL GAPS (1 PARTIAL)        |
  | Failure modes        | 9 rows, 0 CRITICAL GAPS                     |
  | TODOS.md updates     | 3 deferred items (analyzer, edge/NPU,       |
  |                      | partnerships)                               |
  | Scope proposals      | 6 proposed (E1,E2,D4,D5,D6,D7,D8 = 7        |
  |                      | actually), 5 accepted, 1 deferred, 1 skipped|
  | CEO plan             | written (ceo-plans/2026-12-03-agentir-*)    |
  | Outside voice        | pending (codex available)                   |
  | Lake Score           | N/A (mode/scope choices unscored by design) |
  | Diagrams produced    | arch, data-flow, state machine, error flow, |
  |                      | test map, UX flow (6)                       |
  | Stale diagrams found | 0                                           |
  | Unresolved decisions | 0 blocking; 3 pending non-blocking          |
  | Reality rows         | premise-table unverified=n/a (pre-code),    |
  |                      | numbers all [estimated] targets             |
  +====================================================================+
```

## 17. Outside-voice amendments (Codex review, applied 2026-12-03)

All 8 findings accepted (user decision D11). Amendments:

1. **MDP needs a competitive-improvement gate.** §9 adds: "On >=1 named
   customer-relevant workload, AgentIR must show measurable improvement
   over the optimized baseline (cost per completed task or p99 latency)
   WITH quality and memory parity — plus a written stop criterion if no
   workload clears the bar by end of Phase 3." Reproducibility alone is
   not the moat.
2. **Benchmark stack-confound rule.** §12 adds: comparative acceleration
   claims are only published for same-stack comparisons (AgentIR backend
   inside vLLM/SGLang vs XGrammar backend inside the same runtime, Phase
   4+). Until then, PyO3-vs-vLLM numbers are labeled "cross-stack,
   indicative only — does not isolate compiler contribution." Phase-3
   leaderboard shows both, clearly separated.
3. **Feasibility spikes moved before build.** Phase order amended:
   Phase 1a (new, inside Phase 1 gate window) = narrowly-scoped novelty
   review (AW-IR vs RadixAttention/APC/agent papers — go/no-go on the
   wedge) + runtime-control spike (can vLLM/SGLang expose enough KV/
   scheduling control? cheapest possible probe). If either fails, plan
   reverts to HOLD SCOPE before compiler work compounds.
4. **AW-IR execution semantics specified (§10a below).**
5. **North-star metric hardened.** "Cost per successful tool invocation"
   → **cost per successfully completed, fixed task** (includes failed
   attempts, retries, tool errors, and an independent task-success
   oracle). Invocation-level metrics remain diagnostic only. Prevents
   gaming by splitting work or skipping hard calls.
6. **KV-prefix validity key hardened.** Reuse requires: exact token-
   prefix identity (post-tokenization, not text hash) AND engine
   execution fingerprint (model weights hash, adapter/config version,
   position/attention config). Text-hash alone is rejected. T2 test
   extended: mutate tool result AND swap model fingerprint → both must
   invalidate.
7. **Validity contract formalized.** Supported fragment gets a precise
   schema dialect spec (keyword whitelist + semantics doc) in Phase 1;
   validity is proven by independent output validation (schema validator
   + semantic checks), not generation-count alone; token-budget
   exhaustion / premature EOS → explicit `IncompleteOutput` error,
   rejected before tool execution. "100% validity" = 100% on the defined
   fragment under the defined contract — claim scoped accordingly.
8. **Artifact authenticity model.** Distinguish integrity (sha256 detects
   corruption) from authenticity (signature/attestation for enterprise
   distribution). Loader ALWAYS validates structure + resource bounds
   (FSM size, state count, section lengths) regardless of hash; a
   self-consistent malicious artifact is in the threat model. Signing
   keys for artifacts deferred to enterprise tier (Phase 6).

### 10a. AW-IR execution semantics (added per finding 4)

- **Tool-result binding:** node outputs bind by name to downstream
  `inputs` refs; binding resolved at runtime by the executor, not baked
  into the artifact (artifact stores the wiring, not the values).
- **Branch conditions:** expressed as predicate nodes over named values
  (tool result fields, step outputs) with a defined operator set
  (eq/ne/exists/lt/gt on scalars); conditions evaluate deterministically
  at runtime — no LLM-in-the-loop branching inside AW-IR v0.
- **Loops/repeated steps:** v0 supports bounded `repeat` nodes
  (max_iterations, exit predicate) — unbounded cycles remain a compile
  error. Agent self-loops (model decides to continue) map to repeat
  with model-generated exit predicate evaluated per iteration.
- **Trace-derived inputs:** when compiling from a recorded trace, future
  tool results are placeholders (`<runtime>`) — the artifact never
  embeds observed outputs as constants; compile rejects any literal that
  looks like a captured result unless explicitly marked `pin`.
- **MDP demo requirement:** Phase-2 gate adds "one result-dependent
  branch AND one bounded repeat execute correctly end-to-end."
- **Explicit workflow definition (added per outside-voice F1):** AW-IR
  v0 compiles from an explicit workflow definition — typed constants
  and `<runtime>` references declared by the author. Trace import is
  assistive only (fills in observed structure for the author to
  review/edit), never generative: a single trace cannot recover
  unobserved branches, alternative tool calls, or repeat exit
  conditions. "Looks like a captured result" is not a valid
  constant/runtime distinction — literals require explicit `pin`.
- **Tool side-effect execution contract (added per outside-voice F2):**
  the executor defines timeout, retry, cancellation, and
  uncertain-outcome behavior per tool node. A tool may complete an
  external action then time out before its result binds — successful
  dispatch ≠ successful result capture. v0 executor is restricted to
  read-only or explicitly idempotent tools; non-idempotent tools
  require an `idempotency_key` contract or are rejected at compile
  time.

## 18. Eng-review amendments (plan-eng-review, applied 2026-12-03)

Scope Challenge: scope accepted as-is (user D13: no cuts); structure =
Original arrangement — Cargo workspace, ~3 crates (agentir-core,
agentir-cli, agentir-py), split toward ~7 only when boundaries prove.

Applied remedies (user decision D14: apply all):
1. **SC-1:** `git init` + initial commit + git-responsiveness check is the
   literal first Phase-0 action and Phase-0 gate prerequisite (git
   commands verified hanging — blocks CI, decision-search, review-log).
2. **A-1:** AW-IR executor placement is a named Phase-2 gate decision
   (runtime plugin vs in-process library vs AgentIR-side scheduler).
3. **A-3:** Packaging route (maturin wheel / platform matrix / crates.io)
   added to Phase-1/4 deliverables for `pip install agentir`.
4. **Q-1:** §5 names the starting crate set (3 crates) matching D13.
5. **Q-2:** FFI error mapping (Rust taxonomy → Python exceptions) is a
   Phase-1 spec item.

Required-proof additions (approved contracts, no new decisions):
6. **T-1:** `IncompleteOutput` contract tests — token-budget exhaustion
   and premature EOS → explicit error, rejected before tool execution
   (unit + integration).
7. **T-2:** Schema-dialect conformance corpus — per-keyword valid/invalid
   fixtures for the whitelist semantics doc.
8. **T-3:** AW-IR semantics integration tests — result-dependent branch,
   bounded repeat + exit predicate, name-binding, `<runtime>`-placeholder
   and `pin`-literal rejection (§10a).
9. **PF-1:** Bench matrix adds vocab-size and FSM-state-count dimensions
   alongside batch sizes (Phase-3 gate).

Eng-review findings NOT requiring plan changes: design-twice recorded
(AW-IR chosen over runtime-native orchestration — deeper module);
shared-code rubric N/A (greenfield); failure modes 0 critical gaps.

### Outside voice — eng phase (Codex, 2026-12-03; markers invalid → coverage UNVERIFIED)

Codex returned 4 findings; response failed marker validation
(`missing_markers`) so outside coverage is recorded as unverified, but
the findings were substantive and user-approved (D15: apply all):

1. **F1 (High) applied:** §10a now requires an explicit workflow
   definition (typed constants + `<runtime>` refs); trace import is
   assistive only, never generative.
2. **F2 (High) applied:** §10a now has a tool side-effect execution
   contract (timeout/retry/cancel/uncertain-outcome); v0 executor
   restricted to read-only or explicitly idempotent tools.
3. **F3 (High) applied:** §8 adds a customer-discovery track parallel
   to Phases 1–2 (buyer persona, real workflow corpus, WTP signal);
   failure to validate by end of Phase 2 → HOLD SCOPE review.
4. **F4 (Medium) applied:** §9 competitive gate hardened — predeclared
   workloads + meaningful threshold + enforced stop/pivot; a written
   stop criterion alone no longer passes Phase 3.

### Eng Implementation Tasks (synthesized from eng findings)

- [x] **ET1 (P1, human: ~1h / CC: ~5min)** — repo — `git init` in agent-ir/ as FIRST action; initial commit; verify `git rev-parse` responds <5s — landed: repo at `9ab3e6b` (chore: dedicated repo init), toplevel resolves instantly
  - Surfaced by: Scope Challenge SC-1 — git commands hang; blocks all git-dependent tooling
  - Files: agent-ir/ root
  - Verify: `git -C agent-ir rev-parse --show-toplevel` → agent-ir, <5s
- [x] **ET2 (P1, human: ~1d / CC: ~30min)** — evals — `IncompleteOutput` contract tests (budget exhaustion + premature EOS → explicit error pre-tool-execution) — landed: `incomplete_output_contract` (tests/mask.rs: premature end mid-doc, mid-string pending lexeme, complete→Ok), `eof_mid_document_is_incomplete_output` (tests/decode_machine.rs); `finish()` is the single caller gate for both EOS and budget exhaustion per §17.7
  - Surfaced by: Test review T-1 / §17.7 approved contract lacked test row
  - Files: evals/, compiler error paths
  - Verify: tests fail if IncompleteOutput error removed
- [x] **ET3 (P1, human: ~1d / CC: ~30min)** — evals — schema-dialect conformance corpus (per-keyword valid/invalid fixtures) — landed: `tests/schema_dialect.rs` (~30 fixtures: per-keyword valid/invalid, $ref/combinator rejection, oneOf/anyOf/type-array lowering, enum cardinality/type rules, depth + conjoin caps, constraint validation, malformed JSON position)
  - Surfaced by: Test review T-2 / §17.7 dialect spec needs fixtures
  - Files: evals/fixtures/
  - Verify: corpus validates against dialect spec; invalid fixtures rejected
- [x] **ET4 (P2, human: ~2d / CC: ~45min)** — evals — AW-IR semantics integration tests (branch, bounded repeat, name-binding, <runtime>/pin rejection) — done 2026-12-22: 13 tests in `awexec.rs` covering the full §10a operator set (eq/ne/exists/lt/gt), bounded `repeat` (implemented: `{body, max_iterations, until}`, DAG-preserving subroutine design), name-binding, `<runtime>`/`pin` contract (documented spec-vs-v0 gap in AW_IR.md)
  - Surfaced by: Test review T-3 / §10a demo requirement
  - Files: evals/, crates/agentir-core aw-ir executor tests
  - Verify: each §10a semantic has a failing-if-removed test
- [x] **ET5 (P2, human: ~2h / CC: ~10min)** — bench — add vocab-size + FSM-state-count dimensions to bench matrix schema
  - Surfaced by: Performance PF-1
  - Files: benchmarks/ results schema
  - Verify: results JSON carries vocab_size + fsm_states fields
  - Landed: `MaskProvider::table_states` plumbs `MaskTable::explored`
    through `Artifact::provider` → `MaskSession.fsm_states()`; results
    JSON carries `fsm_states` top-level + per-run (197 for the
    tool_call schema at Qwen 151k vocab; `null` for live-compile —
    states unenumerated there). `compile_artifact` gained an optional
    `mask_table_budget`+`tokenizer_json_path` so Python can emit
    table-bound artifacts (previously CLI-only).
- [x] **ET6 (P2, human: ~2h / CC: ~10min)** — packaging — maturin/wheel build path + FFI error-mapping spec doc
  - Surfaced by: A-3 + Q-2
  - Files: agentir-py crate, docs/architecture/
  - Verify: `pip install` from wheel works; error mapping table committed
  - Landed: PYTHON_API.md "Packaging route (A-3)" + error-mapping table
    (ArtifactError row added; hash_artifact→ValueError corrected); wheel
    `pip install` verified macOS arm64 + linux aarch64 (Docker agentir-ci);
    `test_ffi_errors.py` pins the SchemaError/TokenizerError/ArtifactError/
    ValueError mapping (7 tests).

## 19. Design-review decisions (plan-design-review, text-only, 2026-12-03)

UI scope: playground + mask debugger (Phase 4). Mockups deferred to a
Phase-4 design session (user chose text-only passes). DESIGN.md absent —
recommend `/design-consultation` before Phase-4 UI work.

Approved decisions (D16–D19):
- **D16 Navigation:** separate routes + deep-link handoff. Playground
  output gets an "Explain in debugger" action carrying schema+tokens;
  shareable URL per surface. Skeptic→developer journey preserved.
- **D17 First run:** playground opens with a preloaded real-world-ish
  schema (nested tool-call JSON) and output already generated — product
  works in 5 seconds; editable. No empty-textarea dead end.
- **D18 Token-stream encoding:** inline token chips in reading order —
  allowed tokens neutral, blocked dimmed/hatched, sampled token
  highlighted; inspector panel shows FSM state, schema position,
  allow/block reason, lookahead depth. Dense, scannable, dev-tool
  appropriate. FSM-graph view explicitly NOT v1 (own project).
- **D19 Visual tokens (minimal dev-tool spec):** dark surface,
  monospace token stream, one accent for allow + distinct non-color
  treatment for block/dead-end (never color-only), 16px+ body, visible
  field labels. Pinned now to prevent divergent Phase-4 implementations.

Pass ratings (before → after approved fixes):
Pass 1 Info Arch 5→8 (nav+handoff pinned; schema/run-history detail
deferred), Pass 2 States 6→7 (playground states solid; debugger/streaming
states deferred to Phase-4 spec), Pass 3 Journey 5→8 (first-run pinned),
Pass 4 AI Slop 7→9 (encoding pinned; OPERATE mode, no hard rejections),
Pass 5 Design Sys 3→6 (minimal tokens pinned; full system deferred),
Pass 6 Responsive/A11y 6→7 (existing spec kept; keyboard token-nav +
touch targets deferred to Phase-4 spec).

Unresolved (deferred to Phase-4 design session, not blocking MDP):
debugger keyboard navigation spec, schema/run history & share-link
persistence model, streaming/partial-generation visual state,
debugger empty/error states detail, full DESIGN.md token system.

### Design Implementation Tasks

- [x] **DT1 (P2, Phase-4)** — playground — implement per D16/D17/D19: routes, preloaded sample schema, token spec, states from §11 — DONE 2026-12-24: `?schema=` share link, compile→debugger `?air=` handoff, tokenizer persistence + auto-run on open, instrument-dark decode pane, labeled fields; verified live vs `agentir-console` API
- [x] **DT2 (P2, Phase-4)** — debugger — implement per D16/D18/D19: token stream + inspector panel, deep-link handoff from playground — DONE 2026-12-24: instrument-dark panels, labeled fields, 16px stream; NOTE: D18's schema-position/lookahead-depth fields are not exposed by `MaskSession` — inspector shows state_class + mask source instead (see IMPLEMENTATION_MAPPING.md)
- [x] **DT3 (P3, Phase-4 prep)** — run /design-consultation for DESIGN.md before UI build — DONE 2026-12-24: DESIGN.md gained canonical-spec normative sections (Colors/Typography/Layout/Shapes/Components/Do's & Don'ts) verified against the Paper tokens collection (76 tokens); PAPER_DESIGN_REFERENCE.md refreshed to the current file (19 pages, 23 p-5-0 artboards incl. auth/artifact/benchmark screens previously listed as deferred); impeccable doctor coverage finding cleared

## Design Review Completion Summary

```
  +====================================================================+
  |         DESIGN PLAN REVIEW — COMPLETION SUMMARY                    |
  +====================================================================+
  | System Audit         | no DESIGN.md; UI scope = playground+debugger |
  | Step 0               | initial 5/10; text-only mode (user choice)   |
  | Pass 1  (Info Arch)  | 5/10 → 8/10                                  |
  | Pass 2  (States)     | 6/10 → 7/10                                  |
  | Pass 3  (Journey)    | 5/10 → 8/10                                  |
  | Pass 4  (AI Slop)    | 7/10 → 9/10                                  |
  | Pass 5  (Design Sys) | 3/10 → 6/10                                  |
  | Pass 6  (Responsive) | 6/10 → 7/10                                  |
  | Pass 7  (Decisions)  | 4 resolved (D16–D19), 5 deferred            |
  +--------------------------------------------------------------------+
  | NOT in scope         | mockups (deferred), FSM-graph view, full    |
  |                      | design system                                |
  | What already exists  | §11 state/edge/a11y spec reused              |
  | TODOS.md updates     | 0 (deferred items recorded above)           |
  | Approved Mockups     | 0 (text-only mode)                           |
  | Decisions made       | 4 added to plan                              |
  | Decisions deferred   | 5 (listed above)                             |
  | Overall design score | 5/10 → 7/10 (lowest pass = Pass 5 at 6)      |
  +====================================================================+
```

Overall 7/10 — not design-complete; remaining gaps are Phase-4-scoped
and explicitly deferred, not blocking the MDP (Phases 0–3 are non-UI).

## GSTACK REVIEW REPORT

| Review | Trigger | Why | Runs | Status | Findings |
|--------|---------|-----|------|--------|----------|
| CEO Review | `/plan-ceo-review` | Scope & strategy | 1 | ISSUES OPEN→resolved | 8 scope decisions, 7 tasks, 0 critical gaps |
| Outside Review | codex exec (gpt-6.1-sol) | Independent 2nd opinion | 2 | completed (CEO phase); unverified (eng phase — markers invalid, findings applied anyway) | CEO: 8 findings, 8 applied. Eng: 4 findings, 4 applied |
| Eng Review | `/plan-eng-review` | Architecture & tests (required) | 1 | ISSUES OPEN→resolved | 9 findings (1 High git-blocker, 3 Medium/Low arch+quality, 3 test gaps, 1 perf, 1 scope-structure), 6 tasks, 0 critical gaps |
| Design Review | `/plan-design-review` | UI/UX gaps | 1 | ISSUES OPEN→resolved (text-only) | score 5→7/10, 4 decisions (D16–D19), 5 deferred to Phase-4 |
| DX Review | `/plan-devex-review` | Developer experience gaps | 0 | — | — |

- **OUTSIDE COVERAGE:** codex, plan-review phase — CEO phase completed (8 findings, all applied to §17); eng phase response failed marker validation (`missing_markers`) → recorded unverified; its 4 findings were substantive and user-approved/applied (§18). Native fallback unavailable (no Plan subagent type / TaskStop in this harness).
- **CROSS-MODEL:** native reviews (Devin/SWE-2: CEO + eng) vs Codex outside voice — complementary across both rounds. CEO round: Codex caught benchmark confound, metric gaming, KV-key insufficiency, sequencing inversions. Eng round: Codex caught trace-generality gap, tool side-effect contract, missing customer discovery, gate gaming. No unresolved disagreements.
- **VERDICT:** CEO + ENG CLEARED — ready to implement (ET1 `git init` is the literal first action). Design review complete for planned UI (score 7/10; Phase-4-scoped gaps deferred, none blocking MDP).

Approval readiness: PASS — eng-review rows D13 (scope: proceed as scoped, no cuts), D14 (apply all 5 remedies), D15 (apply all 4 outside-voice findings) answered; structure decision = Original arrangement (Cargo workspace, ~3 crates). Prior rows D1–D12 unchanged. Deferred items (D6, edge/NPU, partnerships, AW-IR executor placement→Phase-2 gate, vLLM/SGLang mechanism→Phase-4 spike) recorded.

**UNRESOLVED DECISIONS:**
- Debugger keyboard navigation spec (Phase-4 design session)
- Schema/run history & share-link persistence model (Phase-4)
- Streaming/partial-generation visual state (Phase-4)
- Debugger empty/error states detail (Phase-4)
- Full DESIGN.md token system via /design-consultation (Phase-4 prep)
