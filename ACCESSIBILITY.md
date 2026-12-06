# ACCESSIBILITY.md — AgentIR (WCAG 2.2 AA target)

Target: **WCAG 2.2 Level AA** for all web surfaces (marketing + console).
CLI accessibility: ANSI output must remain parseable when color is stripped
— every status line pairs color with a glyph.

## Requirements

- **Contrast:** body text ≥4.5:1, large text ≥3:1, UI components ≥3:1.
  `--color-ink-faint` (#A6ADB6 on white ≈2.3:1) is restricted to decorative
  metadata only — never for required information; use `--color-ink-muted`
  (#6E7680) for real secondary text.
  Amber accent #E8930C on white is ~2.9:1 — never used for small text;
  `--color-accent-ink` #8A5A00 for amber-colored text; text on amber fills
  uses `--color-on-accent` #1A1206.
- **Keyboard:** full operability; visible focus ring (2px accent, 2px
  offset) on every interactive element; no keyboard traps; ⌘K palette
  reachable via keyboard shortcut shown in tooltip.
- **Screen readers:** mask lattice cells get `role="grid"` +
  `aria-label` per cell ("token 'refund', allowed"); FSM state changes
  announced via `aria-live="polite"` region; token stream is a list, not
  a wall of text.
- **Color independence:** all status communicated by color + glyph + text
  (✓ valid, ✗ invalid, ! stale). Charts include patterns/labels, not hue
  alone.
- **Text scaling:** layout survives 200% zoom; no fixed-height text
  containers that clip.
- **Reduced motion:** `prefers-reduced-motion` disables all animation;
  lattice stagger and progress animations become instant/static.
- **Forms:** labels persistent (not placeholder-only), errors identified
  in text + `aria-describedby`, required fields marked.
- **Touch targets:** ≥24×24px (WCAG 2.2 AA minimum), 44px preferred on
  marketing.
- **Timing:** no time-limited sessions without warning; playground runs
  can be cancelled.

## Testing requirements

- Automated: axe-core in CI on every marketing/console route.
- Manual: keyboard-only pass on playground, debugger, pricing; screen
  reader pass (VoiceOver) on artifact lifecycle and mask debugger.
- Visual: contrast check on both light and dark themes.
- CLI: verify output readability with `NO_COLOR=1` / monochrome terminal.

## Known gaps (tracked in DESIGN_QA.md)

- Dark "instrument" theme (`--color-bg-dark` #0D0F12 palette) contrast
  audit pending.
- Mask debugger grid keyboard navigation spec pending implementation.
