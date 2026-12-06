# PAPER_DESIGN_REFERENCE.md — AgentIR

## File

- **Paper file:** "AgentIR — Brand & Product Design"
- **File ID:** `01M8Z5D67VTMGF3165992C5KHR`
- **URL:** https://app.paper.design/file/01M8Z5D67VTMGF3165992C5KHR
- **Tokens:** 74 design tokens (32 color + 42 type/spacing/layout) in the
  file's tokens collection.
- **Design version:** v1.0 — initial complete pass, 2025-06.

## Pages & artboards

The file has 8 pages (00 Cover & Strategy through 07 Handoff/QA/Governance).
Content was inserted as named frames per page; note that `write_html`
replace-mode inserts produce frame children rather than single wrapped
artboards, so the node IDs below are section-frame IDs, not stable
artboard wrappers. Page IDs: p-1-0 … p-8-0 in order.

Hi-fi artboards (wrapped, exportable) by page:

| Page | Artboards |
|---|---|
| p-5-0 Product UX | Screen—Validity Playground (1107×366), Screen—Mask Debugger (815×410), Screen—CLI & Dev (881×683), Spec—Account & Access (2106×699), Spec—Settings & Billing (2329×533), Spec—Enterprise Admin (1931×569), Screen—Sign In (900×640), Screen—Onboarding (1440×900), Screen—Workspace Settings (1440×900), Screen—Usage & Billing (1440×900) |
| p-6-0 Marketing Site | Web—Homepage (2252×1359), Spec—Marketing Subpages (2212×533), Web—Features (1440×1700), Web—Benchmarks (1440×1500), Web—Docs & Technology (1440×1500), Web—Security (1440×1400) |
| p-6-0 Platform & Commercial | Web—Pricing & Plans (1600×876) |
| p-7-0 Handoff, QA & Governance | Handoff—Tokens, Mapping & QA (1328×966), Spec—Responsive, Motion & A11y (2623×655) |

Spec boards by page (structured spec sheets, not pixel screens):

| Page | Sections |
|---|---|
| p-1-0 Cover & Strategy | Cover/index, brand strategy, strategy boards |
| p-2-0 Research & Creative Direction | competitor research, 3 directions |
| p-3-0 Brand Identity | logo system, color, type, iconography, applications (`FH-0`), character-system evaluation (`CH-*`) |
| p-4-0 Foundations & Components | foundations (`HD-0`), components (`JS-0`, `NG-0`), IA (`PM-0`), journeys (`RD-0`), low-fi wireframes (`WF-*`) |
| p-7-0 Platform & Commercial | pricing flow/commercial journey sections |
| p-8-0 Handoff, QA & Governance | handoff spec detail |

Known node IDs from creation: cover `1-0`, brand strategy `2M-0`,
applications `FH-0`, foundations `HD-0`, core components `JS-0`,
data/feedback `NG-0`, IA `PM-0`, journeys `RD-0`. Section content IDs
rotate on each edit — re-discover via `get_basic_info`/`get_children`
rather than caching.

## Status & gaps

Complete: tokens, brand identity (logo/color/type/iconography/
applications), character-system decision (no mascot — lattice is the
brand agent), foundations, core+data components, IA, journeys, low-fi
wireframes, playground, mask debugger, CLI output, account/auth/
onboarding/offboarding, artifact library + detail, benchmarks, settings,
billing, enterprise admin, marketing homepage + subpage specs, pricing,
responsive/motion/a11y/prototype specs, handoff spec.

Repo-side handoff assets: `docs/design/tokens/tokens.json`,
`docs/design/tokens/tokens.css`, `docs/design/assets/logo-mark*.svg`.

Deferred (specified in repo docs, not yet drawn at high fidelity):
signup/password-recovery/MFA/invite screens (covered by spec boards +
Sign In reference), remaining marketing pages (/how-it-works, /enterprise,
/blog, /about, /contact — covered by Spec—Marketing Subpages), artifact
library + run-detail screens, console benchmark views, mobile/tablet
variants, usability testing (requires participants).

Honesty note: the Web—Benchmarks artboard intentionally ships placeholder
figures labeled "design preview" — real numbers publish only with
reproducible `agentir bench` runs per AGENTS.md claims policy.

## Rules for using this file

- Treat Paper as source of truth for visuals; repo docs for rules.
- When a screen ships, add its Paper node ID to IMPLEMENTATION_MAPPING.md.
- Do not diverge silently: log discrepancies in DESIGN_QA.md.
