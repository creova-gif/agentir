# DESIGN_SYSTEM.md — AgentIR Tokens & Foundations

Source of truth: Paper file `01M8Z5D67VTMGF3165992C5KHR`, tokens collection
(76 tokens). This file is the human-readable mirror; generated code tokens
live in `src/design/tokens.*` once the frontend lands (see
`docs/design/IMPLEMENTATION_MAPPING.md`).

## Layers

1. **Primitive tokens** — raw values (`--color-accent: #E8930C`,
   `--spacing-4: 16px`).
2. **Semantic tokens** — purpose (`--color-surface`, `--color-ink`).
3. **Component tokens** — per-component (`--btn-primary-bg`).

## Color

Light theme (default) — values verified against the Paper tokens
collection; do not drift:

| Token | Value | Notes |
|---|---|---|
| bg | #FFFFFF | page |
| surface | #F5F6F7 | cards, panels |
| surface-raised | #FFFFFF | popovers, dialogs |
| border | #E2E5E9 | hairlines, inputs |
| border-strong | #C6CBD1 | hover borders |
| ink | #12151A | primary text |
| ink-secondary | #4B525B | secondary text |
| ink-muted | #6E7680 | tertiary text |
| ink-faint | #A6ADB6 | metadata (≥12px only) |
| accent | #E8930C | signal amber — fills, icons, focus |
| accent-strong | #B96F05 | pressed/hover accent |
| accent-subtle | #FBF1DE | amber tint bg |
| accent-ink | #8A5A00 | amber text on light (AA) |
| on-accent | #1A1206 | text/icons on amber fills |
| success / -subtle | #1E8E4F / #E7F4EC | valid, CERTIFIED |
| success-ink | #14663B | green text on light (AA) |
| warning / -subtle | #B96F05 / #FBF1DE | STALE, caution |
| error / -subtle | #C0392B / #FAEBE8 | invalid, FAILED |
| info / -subtle | #2F6FED / #EBF1FD | links, neutral notices |
| mask-allowed / blocked / active | #DCE7F5 / #EDEFF1 / #E8930C | mask lattice only |

Dark "instrument" theme: bg #0D0F12, surface #16191E, raised #1D2127,
border #2A2F37, ink #E8EAED, ink-secondary #9AA3AD, accent #F0A93B.

CLI ANSI theme (on #0D0F12): success/error/accent use the semantic hues
brightened for terminal contrast; muted #6E7680. Under `NO_COLOR=1` all
color collapses to plain text — glyphs carry meaning.

## Typography

| Role | Family | Weights | Notes |
|---|---|---|---|
| display | IBM Plex Sans Condensed | 500, 700 | headings, hero, numbers in marketing |
| sans | IBM Plex Sans | 400, 500, 600 | all UI text |
| mono | JetBrains Mono | 400, 600 | code, tokens, CLI, FSM states, metrics |

Type scale tokens (px): xs 12, sm 14, base 16, lg 18, xl 20, 2xl 24,
3xl 30, 4xl 40, 5xl 56, 6xl 72. Tracking: tight −0.02em (display),
wide +0.08em (uppercase mono labels). Leading: tight 115%, normal 150%,
relaxed 170%.

## Spacing

4px base scale tokens: 4, 8, 12, 16, 20, 24, 32, 40, 48, 64, 80, 96
(`--spacing-1` … `--spacing-24`).
Component padding: 8/12 (dense), 16 (default), 24 (comfortable).
Section gaps: 48–96.

## Layout

- Breakpoints: md 768, lg 1024, xl 1280. Artboards designed at 1440.
- Max content width: ~1200px marketing, 1440px console.
- Grid: console uses fixed ~220px sidebar + fluid main; marketing centered
  single column.
- Radius tokens: xs 3, sm 6, md 10, lg 14, full 999.
- Borders: 1px hairline `--color-border`; elevation via surface step +
  subtle shadow `0 1px 2px rgba(18,21,26,.06)`.

## Motion

- Durations: 120ms micro (hover/focus), 200ms transitions, 320ms reveals.
- Easing: `cubic-bezier(0.2, 0, 0, 1)` standard; no bouncy springs.
- Mask lattice cells may stagger-fade on load (60ms stagger, once).
- `prefers-reduced-motion`: all animation → instant; progress bars become
  static fills.

## Iconography

24px grid, 1.5px stroke, rounded caps. Lucide-style line icons; no filled
icons except status glyphs (✓ ✗ !). Mask-lattice glyph is the only
branded icon.
