# UI_UX_STANDARDS.md — AgentIR

## Principles

1. **Evidence over claims.** Every metric on screen cites its run/manifest.
   Unknown data renders as an explicit empty/error state, never a fake number.
2. **State is explicit.** Artifact lifecycle (DRAFT → TESTED → VERIFIED →
   CERTIFIED / STALE / FAILED) is always visible via badge + text.
3. **Terminal parity.** Anything doable in console must be doable in CLI;
   console screens document their CLI equivalent in a footer hint.
4. **No color-only meaning.** Status = color + glyph + label.

## Components (canonical set)

Buttons (primary=ink or amber fill, secondary=border, ghost), icon buttons,
inputs, textarea, select, search, command palette (⌘K), checkbox, radio,
toggle, tabs, sidebar nav, breadcrumbs, tooltip, popover, dialog, drawer,
card, table/data grid, filters, pagination, charts, status badge, toast,
progress, file uploader, date picker, empty state, skeleton, error state,
offline/permission states.

Every interactive component ships: default, hover, active, focus-visible,
selected, disabled, loading, plus success/warning/error where applicable.
Focus ring: 2px `--color-accent` offset 2px — never removed.

## AgentIR-specific components

- **MaskGrid** — lattice of allowed/blocked/active cells; cell = token
  candidate; legend required on first use.
- **TokenStream** — mono token chips; valid tokens plain, invalid chips get
  error-subtle bg + strikethrough reason on hover.
- **FsmStatePanel** — current FSM state, expected vocabulary, transition
  count; mono throughout.
- **CandidateMask** — allow/block list with reason strings ("wrong type at
  refund.amount").
- **MetricTile** — big mono number + label + run-ID link.
- **ArtifactBadge** — lifecycle state chip (DRAFT grey, TESTED blue,
  VERIFIED green, CERTIFIED dark-green, STALE amber, FAILED red).
- **AnsiTheme** — CLI output renderer mapping ANSI→token colors.

## Layout rules

- Console: 220px sidebar, topbar 48px, content max 1200px, 16–20px gutters.
- Marketing: centered 1200px, section padding 96px vertical.
- Side-by-side comparisons (playground) split 50/50 with labeled panes —
  never carousel.
- Tables: right-align numerics, mono for IDs/hashes, sticky header on
  scroll, row hover surface step.

## Interaction standards

- Destructive actions require typed confirmation or dialog with explicit
  consequence text ("This revokes 3 API keys").
- Long operations show determinate progress when possible; otherwise
  skeleton + elapsed time.
- CLI errors always print the fix: unsupported fragment → nearest supported
  form; runtime mismatch → version pin; mask miss → step number for
  `agentir explain`.
- Copy buttons on every code block, artifact ID, and run ID.

## Empty/error/offline states

Every data view has: loading skeleton, empty (with CTA), error (with retry +
CLI fallback hint), offline banner. Empty states use the mask-lattice motif,
not illustrations of people.
