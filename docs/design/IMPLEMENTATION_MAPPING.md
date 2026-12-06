# IMPLEMENTATION_MAPPING.md — AgentIR

Maps Paper artboards → routes → code components. Update on every shipped
screen. `design_version` = Paper file version/date; `impl_version` = code.

## Token pipeline

Paper tokens (74) → export CSS custom properties + JSON →
`src/design/tokens.css`, `src/design/tokens.json` (frontend TBD — see
SCREEN_INVENTORY for stack decision) → Tailwind/CSS-var mapping per
`DESIGN_SYSTEM.md`.

## Screen → route → components

| Paper section (p-5-0) | Route | Components | Status |
|---|---|---|---|
| Playground (`PG-*` frames) | /console/playground | AppShell, SidebarNav, MaskGrid, TokenStream, MetricTile, SchemaPicker | design only |
| Mask Debugger (`MD-*` frames) | /console/debugger/:artifact | FsmStatePanel, CandidateMask, TokenTimeline, AnsiHint | design only |
| CLI (`YW-0`, `Z0-0`) | agentir CLI | AnsiTheme, ResultLine, FixHint, DoctorReport | design only |
| Homepage (`MKT-*` frames, `1CC-0`, p-6-0) | / | `site/index.html` + `site/assets/{tokens,site}.css`, `site/assets/site.js` (MarketingNav, Hero, MaskLatticeDivider, EvidenceCard×3, HowItWorks×3, SiteFooter) | built (static HTML/CSS/JS, no framework) |
| Pricing (`125-0`/`128-0`/`137-0`, p-7-0) | /pricing | PlanCard, FeatureList, CommercialJourney | design only |
| Handoff/QA (p-8-0) | n/a | TokenExporter spec | design only |

Node IDs are re-discovered per session via `get_basic_info` — see
`PAPER_DESIGN_REFERENCE.md`.

## Component → code file (planned)

```
web/src/components/
  ui/            Button, Input, Select, Dialog, Toast, Badge, Skeleton…
  agentir/       MaskGrid, TokenStream, FsmStatePanel, CandidateMask,
                 MetricTile, ArtifactBadge, ArtifactTable, LeaderboardRow,
                 AnsiTheme, RunCard, EnvManifest, UsageMeter, AuditLogRow
  marketing/     MarketingNav, Hero, MaskLattice, EvidenceCard, PlanCard
  shell/         AppShell, SidebarNav, Topbar, CommandPalette
cli/src/output/  theme.rs (ANSI), render.rs (ResultLine/FixHint)
```

## Version tracking

| Surface | design_version | impl_version | discrepancies |
|---|---|---|---|
| Tokens | Paper v1.0 (74) | — | none yet |
| Playground | Paper v1.0 | — | — |
| Debugger | Paper v1.0 | — | — |
| CLI theme | Paper v1.0 | — | — |
| Marketing home | Paper v1.0 | — | — |
| Pricing | Paper v1.0 | — | — |

Fill `impl_version` when code lands; log every visual/behavioral delta in
`DESIGN_QA.md`.
