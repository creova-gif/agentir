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
