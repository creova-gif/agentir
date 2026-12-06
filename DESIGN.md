# DESIGN.md — AgentIR Design Governance

Canonical entry point for all design work on AgentIR. Every UI, brand, and
user-facing surface must conform to the system defined here and in the files
below. The authoritative visual source is the Paper file
"AgentIR — Brand & Product Design"
(`01M8Z5D67VTMGF3165992C5KHR`); see
`docs/design/PAPER_DESIGN_REFERENCE.md` for the artboard index.

## Documents

| File | Scope |
|---|---|
| `BRAND_GUIDELINES.md` | Identity, logo, color, typography, voice, applications |
| `DESIGN_SYSTEM.md` | Tokens (color/type/spacing/layout), foundations |
| `UI_UX_STANDARDS.md` | Components, interaction states, layout rules |
| `ACCESSIBILITY.md` | WCAG 2.2 AA requirements and testing |
| `docs/design/INFORMATION_ARCHITECTURE.md` | Surfaces, sitemap, navigation, roles |
| `docs/design/USER_JOURNEYS.md` | Journeys J1–J3 + support flows |
| `docs/design/COMPONENT_INVENTORY.md` | Component catalog + code mapping |
| `docs/design/SCREEN_INVENTORY.md` | Every screen/route and its status |
| `docs/design/PAPER_DESIGN_REFERENCE.md` | Paper file ID, pages, artboard IDs |
| `docs/design/IMPLEMENTATION_MAPPING.md` | Design → route → component mapping |
| `docs/design/DESIGN_QA.md` | QA checklist and release gates |

## Product surfaces

1. **CLI** (`agentir`) — primary surface; terminal output is a designed
   surface with ANSI color semantics (green=valid, red=invalid, amber=action).
2. **Console** (`agentir.dev` app) — playground, mask debugger, artifacts,
   benchmarks, settings. Light-mode default; dark "instrument" theme.
3. **Marketing site** (`agentir.dev`) — evidence-backed; no fabricated
   metrics, logos, or testimonials.

## Non-negotiables

- Claims must be evidence-backed. Never render unimplemented features as
  operational. Benchmarks cite run IDs and env manifests.
- Mask state is never communicated by color alone — always pair with glyph
  or text (✓/✗/ALLOW/BLOCK).
- Artifacts follow the lifecycle states DRAFT → TESTED → VERIFIED →
  CERTIFIED / STALE / FAILED; the UI must display the state explicitly.
- Every new screen/feature gets a Paper artboard and a row in
  `SCREEN_INVENTORY.md` before implementation.

## Design versioning

Track `design_version` (Paper file + date) and `impl_version` (code) in
`docs/design/IMPLEMENTATION_MAPPING.md`. Discrepancies are logged there,
not silently diverged.
