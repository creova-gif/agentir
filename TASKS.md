# agent-ir — Execution Checklist

## Wave 1: Day 1–5 Setup
- [ ] Implement Rust JSON-Schema to token-mask FSM compiler for objects, strings, enums, and ints
- [ ] Expose PyTorch LogitsProcessor via PyO3 verifying 100% valid JSON on 50 generations
- [ ] Add deterministic jump-forward decoding for fixed JSON keys
- [ ] Benchmark forward-passes saved (%) vs. unconstrained decoding

## Wave 2: MVP & Eval Gate
- [ ] Write ADR-001 in `docs/adr/`
- [ ] Build core deterministic engine + unit/security tests
- [ ] Pass CI checks cleanly
