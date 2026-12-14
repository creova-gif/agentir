# DESIGN_QA.md — AgentIR

Design QA checklist + release gates. Run before declaring any design or
screen complete. Distinguish internal design review from customer
usability testing — the latter requires real users.

## Per-artboard review

- [ ] Spacing uses 4px scale; no arbitrary values.
- [ ] Colors come from tokens; no raw hex outside token definitions.
- [ ] Type roles correct (display/sans/mono); mono for code/metrics only.
- [ ] All interactive elements have default/hover/focus/disabled states.
- [ ] Status never color-only (glyph + text present).
- [ ] Mask lattice cells labeled; legend on first use.
- [ ] Metrics cite run IDs / env manifests.
- [ ] Empty, loading, error, offline states designed.
- [ ] CLI equivalent noted on console screens.

## Cross-cutting audits

- [ ] Navigation consistent across console screens.
- [ ] Component reuse validated — no one-off duplicates of catalog
      components (`COMPONENT_INVENTORY.md`).
- [ ] Responsive: 1440 → 768 → mobile behavior defined.
- [ ] Dark "instrument" theme parity for console; marketing stays light.
- [ ] WCAG 2.2 AA: contrast, keyboard, SR labels, reduced motion
      (`ACCESSIBILITY.md`).
- [ ] Commercial journey complete: trial → checkout → invoice → cancel →
      export.
- [ ] Onboarding + offboarding flows present.
- [ ] Competitive moats visible: playground, debugger, benchmarks,
      artifact lifecycle — none hidden behind generic UI.
- [ ] No fabricated customers, logos, testimonials, or metrics.
- [ ] Engineering feasibility reviewed (Rust/CLI constraints, PyO3,
      vLLM/SGLang integration surfaces).

## Release gates

1. Token parity CI: exported tokens == Paper tokens (hash check).
2. axe-core clean on all marketing + console routes.
3. Keyboard-only pass on J1/J2/J3 critical paths.
4. `NO_COLOR=1` CLI output still communicates status via glyphs.
5. SCREEN_INVENTORY updated; IMPLEMENTATION_MAPPING versions bumped.
6. Usability test scheduled for J1 with ≥3 target users (not yet done —
   tracked as open item).

## Open items

- [ ] Dark-theme contrast audit.
- [ ] Mask debugger keyboard grid navigation.
- [ ] Hi-fi mockups for remaining spec-board screens (signup/forgot-password,
      verify-email/mfa, org/invite, benchmark run detail, enterprise admin) —
      HTML mockups shipped for login, onboarding, playground, debugger,
      artifacts, artifact, benchmarks, settings, billing (`ui/`), and
      enterprise/about/blog/contact/privacy/terms (`site/`).
- [ ] Responsive artboards for tablet/mobile (behavior specced on
      `RS-*` board, not drawn).
- [ ] Usability test scheduled for J1 with ≥3 target users (not yet done —
      requires participants).
- [ ] Prototype hotspot links once frontend stack is chosen.
- [ ] Logo wordmark lockups as SVG (mark SVGs shipped in
      `docs/design/assets/`; wordmark is type-set, not outlined).
