# Shared Engineering Standards (Antigravity, Claude, Devin, GStack)

1. **Architecture & Decisions:** Record every non-trivial design choice in `docs/adr/` using `docs/adr/000-template.md`.
2. **Code Quality & Static Analysis:**
   - **Python:** Python 3.12+, `mypy --strict`, `ruff check`, Pydantic v2. Use `decimal.Decimal` for financial/claims math.
   - **Rust:** `rustfmt`, `cargo clippy -- -D warnings`, `cargo audit`. Never use `.unwrap()` or `.expect()` in production paths.
3. **Testing & Verification:** Every PR must include deterministic unit/security tests. Never claim benchmarks without running them.
4. **Security:** Never commit `.env` files, API keys, or real customer/claimant/candidate PII.

## Moat Policy (per docs/product/MASTER_PLAN.md §14 — mandatory from Phase 0)

AgentIR is built on seven compounding moats; every change must state which
moat it serves or why it doesn't.

- **Moat register:** `moat-register.yaml` (repo root, Phase 3) is the
  machine-readable source of truth. Maturity M0 hypothesis → M6 durable;
  nothing counts as a moat until M3-verified (named benchmark, pinned
  environment, committed results, independent re-run script).
- **PR moat fields:** every PR description must answer: which moat does
  this advance? what evidence (run ID, commit, experiment) backs any
  capability claim? Fields activate when the register schema ships (Phase 3).
- **Replication challenge:** at each milestone, write down how a well-funded
  competitor could replicate the last milestone's advantage and what would
  still hold — record it in the relevant `docs/` evidence register.
- **No fabricated claims:** benchmark numbers cite run ID + commit +
  command; synthetic/lab/pilot/production results are labeled separately.
- **Docs are evidence registers:** `docs/{strategy,research,business,
  evaluation,legal,roadmap,architecture}/` entries cite real runs or are
  marked "no evidence yet" — never aspirational essays.

## Design Governance (mandatory for any UI/UX/brand work)

Read `DESIGN.md` first — it indexes the full system. Rules:

- **Source of truth:** Paper file `01M8Z5D67VTMGF3165992C5KHR`
  ("AgentIR — Brand & Product Design"). Artboard index in
  `docs/design/PAPER_DESIGN_REFERENCE.md`.
- **Tokens only:** all color/spacing/type comes from the token set in
  `DESIGN_SYSTEM.md` (76 Paper tokens). No raw hex/px in UI code.
- **Status = color + glyph + text.** Artifact lifecycle states
  (DRAFT→TESTED→VERIFIED→CERTIFIED/STALE/FAILED) are always explicit.
- **Evidence-backed UI:** metrics cite run IDs/env manifests; never render
  unimplemented features as operational; no fabricated logos/testimonials.
- **CLI parity:** every console capability documents its `agentir` CLI
  equivalent; ANSI output keeps glyph semantics under `NO_COLOR=1`.
- **Accessibility:** WCAG 2.2 AA per `ACCESSIBILITY.md` — visible focus,
  no color-only meaning, reduced-motion support.
- **Before implementing a screen:** confirm it exists in Paper (or add an
  artboard) and has a row in `docs/design/SCREEN_INVENTORY.md`; map it in
  `docs/design/IMPLEMENTATION_MAPPING.md` when it ships.
- **Review gate:** `docs/design/DESIGN_QA.md` checklist must pass before
  a UI PR merges.


## Moat-Driven Product Engineering Policy (Permanent Directive)

Every engineering task, architecture decision, and pull request in this repository MUST treat competitive defensibility as a first-class engineering requirement:

1. **Build Product + Moats Together:** Never ship easily replicated CRUD wrappers or defer defensibility to post-launch.
2. **Seven-Moat Evaluation:** Evaluate significant features against the seven moats — **Process Power**, **Proprietary Resources**, **Switching Costs** (value-driven, never data hostage), **Counter-Positioning**, **Brand Trust**, **Network Effects** (only where genuinely applicable), and **Scale Economies** — prioritizing the 2–3 primary moats documented in `docs/strategy/moat_register.yaml`.
3. **Honest Moat Maturity Gates (M0–M6):**
   - `M0` Hypothesis → `M1` Research → `M2` Prototype → `M3` Verified (reproducible benchmark) → `M4` Commercial (paying customer validation) → `M5` Compounding → `M6` Durable.
   - Never classify a documented plan as an implemented moat or a prototype as a proven durable advantage.
4. **Replication Challenge:** Before major milestones, test what a competitor with frontier AI coding agents could clone in 24h / 1 week / 3 months and harden the multi-year defensible core.
5. **Lawful Data Rights & Portability:** Never train on or reuse customer data without explicit authorization. Keep customer data exportable and portable.
6. **Living Moat Register:** Update `docs/strategy/moat_register.yaml` whenever capabilities, benchmarks, or maturity gates advance.
