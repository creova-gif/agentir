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

The sections below are a condensed normative mirror of the system docs —
canonical `DESIGN.md`-spec headings so agents and tooling get real values
without chasing links. When a summary row and a system doc disagree, the
system doc wins; when any repo doc and the Paper tokens collection
disagree, Paper wins.

## Colors

Amber `#E8930C` (`--color-accent`) is the **only** chromatic brand accent —
semantic colors are reserved for state. Light theme is the default; the
dark "instrument" theme uses `--color-*-dark` tokens.

| Role | Token | Value (light) |
|---|---|---|
| Page / cards / popovers | `bg` / `surface` / `surface-raised` | #FFFFFF / #F5F6F7 / #FFFFFF |
| Primary → faint text | `ink` → `ink-secondary` → `ink-muted` → `ink-faint` | #12151A / #4B525B / #6E7680 / #A6ADB6 (≥12px only) |
| Hairlines / hover borders | `border` / `border-strong` | #E2E5E9 / #C6CBD1 |
| Accent / hover / tint / text-on-light / text-on-fill | `accent` / `accent-strong` / `accent-subtle` / `accent-ink` / `on-accent` | #E8930C / #B96F05 / #FBF1DE / #8A5A00 / #1A1206 |
| Valid, CERTIFIED | `success` / `success-subtle` / `success-ink` | #1E8E4F / #E7F4EC / #14663B |
| Invalid, FAILED | `error` / `error-subtle` | #C0392B / #FAEBE8 |
| STALE, caution | `warning` / `warning-subtle` | #B96F05 / #FBF1DE |
| Links, notices | `info` / `info-subtle` | #2F6FED / #EBF1FD |
| Mask cells only | `mask-allowed` / `mask-blocked` / `mask-active` | #DCE7F5 / #EDEFF1 / #E8930C |

Never use amber for error/success states; never put white text on amber
(use `--color-on-accent`); mask colors appear only in mask-lattice UIs.
Dark theme: bg #0D0F12, surface #16191E/#1D2127, border #2A2F37,
ink #E8EAED/#9AA3AD, accent #F0A93B.

## Typography

| Role | Family (SIL OFL) | Weights |
|---|---|---|
| Display — headings, hero, marketing numbers | IBM Plex Sans Condensed | 700, 500 |
| All UI text | IBM Plex Sans | 400/500/600 |
| Code, tokens, CLI, FSM states, artifact names, metrics | JetBrains Mono | 400/600 |

Scale (px): 12/14/16/18/20/24/30/40/56/72. Tracking: −0.02em display,
+0.08em uppercase mono labels. Leading: 115% tight / 150% normal /
170% relaxed. Numbers in dashboards use `tabular-nums`.

## Layout

- 4px spacing scale (tokens 4–96); padding 8/12 dense, 16 default,
  24 comfortable; section gaps 48–96.
- Breakpoints 768/1024/1280; artboards at 1440. Console: 220px sidebar,
  48px topbar, ≤1200px content, 16–20px gutters. Marketing: centered
  1200px, 96px section padding.
- Motion: 120ms micro / 200ms transitions / 320ms reveals,
  `cubic-bezier(0.2,0,0,1)`; no springs. `prefers-reduced-motion` →
  all animation instant.
- Icons: 24px grid, 1.5px stroke, rounded caps, Lucide-style line icons.
  No filled icons except status glyphs (✓ ✗ !). The mask lattice is the
  only branded icon/motif.

## Shapes

- Radii: 3 / 6 / 10 / 14px / full (`--radius-xs`…`--radius-full`).
- Borders: 1px hairline `--color-border`.
- Elevation: surface step + subtle shadow `0 1px 2px rgba(18,21,26,.06)` —
  no heavy drop shadows, no gradients.

## Components

Canonical set in `UI_UX_STANDARDS.md` (buttons, inputs, ⌘K palette, tabs,
dialog, tables, charts, badges, toasts, empty/error/offline states…).
Every interactive component ships default/hover/active/focus-visible/
selected/disabled/loading (+ success/warning/error where applicable).
Focus ring: 2px `--color-accent`, offset 2px — never removed.

AgentIR-specific: **MaskGrid** (lattice cells + legend), **TokenStream**
(mono chips, invalid = error-subtle + strikethrough reason),
**FsmStatePanel** (state/expected vocab/transitions, mono),
**CandidateMask** (allow/block list with reason strings),
**MetricTile** (mono number + label + run-ID link), **ArtifactBadge**
(lifecycle chip: DRAFT grey, TESTED blue, VERIFIED green, CERTIFIED
dark-green, STALE amber, FAILED red), **AnsiTheme** (ANSI→token colors).

## Do's and Don'ts

- Claims must be evidence-backed. Never render unimplemented features as
  operational. Benchmarks cite run IDs and env manifests.
- Mask state is never communicated by color alone — always pair with glyph
  or text (✓/✗/ALLOW/BLOCK).
- Artifacts follow the lifecycle states DRAFT → TESTED → VERIFIED →
  CERTIFIED / STALE / FAILED; the UI must display the state explicitly.
- Every new screen/feature gets a Paper artboard and a row in
  `SCREEN_INVENTORY.md` before implementation.
- Voice: sentence case, short declaratives, numbers over adjectives.
  Approved tagline: "Constrained decoding, compiled."
- The mask-lattice motif (allowed/blocked/active cells) is the signature
  visual — hero dividers, empty states, favicon texture. Keep it
  geometric: equal cells, consistent gap.

## Design versioning

Track `design_version` (Paper file + date) and `impl_version` (code) in
`docs/design/IMPLEMENTATION_MAPPING.md`. Discrepancies are logged there,
not silently diverged.
