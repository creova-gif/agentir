# BRAND_GUIDELINES.md — AgentIR

## Identity

AgentIR is a grammar-constrained inference compiler for agent workflows:
JSON/Pydantic tool schemas compile to Rust token-mask FSMs (`.air` artifacts)
with deterministic jump-forward decoding. Positioning: a precision
measurement instrument, not an AI chatbot wrapper.

- **Purpose:** make structured agent output valid by construction and fast
  by compilation.
- **Positioning:** "Constrained decoding, compiled." The terminal is the
  product; the console is the proof.
- **Archetype:** The Instrument — precise, calibrated, trustworthy, dry wit
  permitted; never hype.
- **Audience:** ML platform engineers, infra leads, agent-framework teams.

## Logo

- **Mark:** 2×2 mask-lattice grid. Top-left cell filled signal amber
  (#E8930C); the other three cells neutral (#D7DBDF on light, #3A4552 on
  dark). Represents allowed/blocked token states.
- **Wordmark:** "AgentIR" in IBM Plex Sans Condensed 700. Product names lowercase in
  CLI (`agentir`), capitalized in prose (`AgentIR`).
- **Lockups:** horizontal (mark + wordmark) for nav/app; vertical for
  covers/splash; monochrome (single-ink) variant for print/favicons.
- **Clear space:** ≥ height of the amber cell on all sides. Min size:
  16px mark, 10px wordmark. Never recolor cells independently, never add
  gradients/shadows to the mark.
- **Incorrect usage:** stretching, rotating, recoloring single cells,
  placing on busy imagery without a plate, animating cells in marketing
  hero (the lattice motif may animate elsewhere — see Motion).

## Color

| Token | Hex | Use |
|---|---|---|
| `--color-accent` | #E8930C | Signal amber — primary action, brand mark cell, focus accent |
| `--color-accent-strong` | #B96F05 | Hover/pressed accent |
| `--color-accent-subtle` | #FBF1DE | Amber tint backgrounds |
| `--color-accent-ink` | #8A5A00 | Amber text on light surfaces (AA) |
| `--color-on-accent` | #1A1206 | Text/icons on amber fills |
| `--color-ink` | #12151A | Primary text, dark surfaces |
| `--color-ink-secondary` | #4B525B | Secondary text |
| `--color-ink-muted` | #6E7680 | Tertiary text |
| `--color-ink-faint` | #A6ADB6 | Metadata, placeholders (≥12px only) |
| `--color-bg` | #FFFFFF | Page background (light) |
| `--color-surface` | #F5F6F7 | Cards, panels |
| `--color-border` | #E2E5E9 | Hairlines |
| `--color-bg-dark` | #0D0F12 | Instrument dark theme |
| `--color-success` | #1E8E4F | Valid / CERTIFIED / allowed |
| `--color-error` | #C0392B | Invalid / FAILED / blocked |
| `--color-warning` | #B96F05 | STALE / caution |
| `--color-info` | #2F6FED | Links, neutral notices |
| `--color-mask-allowed` | #DCE7F5 | Mask cell: allowed |
| `--color-mask-blocked` | #EDEFF1 | Mask cell: blocked |
| `--color-mask-active` | #E8930C | Mask cell: active/selected |

Dark theme mirrors these under `--color-bg-dark` (#0D0F12) surfaces with
`--color-accent-dark` #F0A93B. Full token list (74 tokens) in
`DESIGN_SYSTEM.md` and the Paper tokens collection.

**Rules:** amber is the only chromatic brand accent — semantic colors are
reserved for state. Never use amber for error/success states. Mask colors
appear only in mask lattice visualizations and debugger UIs. Text on amber
fills uses `--color-on-accent` (#1A1206), not white.

## Typography

- **Display:** IBM Plex Sans Condensed (700 for headlines, 500 for subheads). License:
  SIL OFL — free for commercial use.
- **UI/body:** IBM Plex Sans (400/500/600). SIL OFL.
- **Code/metrics/CLI:** JetBrains Mono (400/600). SIL OFL. All artifact
  names, FSM states, token values, commands, numbers render in mono.
- **Numbers:** tabular figures in dashboards (`font-variant-numeric:
  tabular-nums`).

Scale: display 64/40/32 → headings 24/20/16 → body 14/13 → metadata 12/11
mono uppercase for labels.

## Voice & messaging

- Sentence case. Short declarative sentences. Numbers over adjectives.
- Say what the compiler guarantees ("100% first-pass validity on supported
  fragments") not what it hopes ("revolutionary", "seamless").
- CLI commands in mono: `agentir compile`, `agentir doctor`, `agentir bench`,
  `agentir explain`, `agentir export`.
- Tagline candidates (approved): "Constrained decoding, compiled."
  Alternatives explored on the Brand Strategy board.

## Signature motif — mask lattice

Rows of square cells showing allowed (green tint) / blocked (neutral) /
active (amber tint) states. Used as hero divider on marketing, empty-state
illustration, favicon texture, OG image background, and debugger accents.
Keep it geometric: equal cells, 4–6px radius, consistent gap.

## Applications

Business cards, letterhead, email signature, OG images, GitHub banner,
presentation template, docs header, and launch graphics are designed on the
"11 — Brand Applications" artboard. Merchandise is out of scope.
