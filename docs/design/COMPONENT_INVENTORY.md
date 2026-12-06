# COMPONENT_INVENTORY.md — AgentIR

Status: `design` = spec'd in Paper, `built` = implemented in code.
Paper artboards: "13a — Core Components", "13b — Data & Feedback",
"17 — Playground", "18 — Mask Debugger", "19 — CLI & Dev Experience".

## Primitives

| Component | Variants | States | Paper | Code |
|---|---|---|---|---|
| Button | primary, secondary, ghost, danger | default/hover/active/focus/disabled/loading | 13a | — |
| IconButton | default, ghost | + selected | 13a | — |
| Input / Textarea | default, error, mono | + focus, disabled | 13a | — |
| Select / Combobox | default, grouped | + open, empty | 13a | — |
| Checkbox / Radio / Toggle | — | checked/indeterminate/disabled | 13a | — |
| Tabs / Breadcrumbs / Tooltip / Popover | — | — | 13a | — |
| Dialog / Drawer | confirm, form, destructive | + focus trap | 13a | — |
| Toast | success/info/warning/error | auto-dismiss | 13a | — |
| Badge / StatusDot | semantic colors | — | 13a | — |
| Skeleton / EmptyState / ErrorState | — | — | 13b | — |
| FileUploader / DatePicker / Pagination | — | — | 13a | — |

## AgentIR-specific

| Component | Purpose | Paper | Code |
|---|---|---|---|
| MaskGrid | token-candidate lattice (allowed/blocked/active) | 17, 18 | — |
| TokenStream | constrained vs free decode panes | 17 | — |
| FsmStatePanel | current state, vocab, transitions | 18 | — |
| CandidateMask | allow/block rows + reason strings | 18 | — |
| MetricTile | metric + run-ID citation | 17, 20 | — |
| ArtifactBadge | lifecycle state chip | 13b, 17 | — |
| ArtifactTable | library w/ state, version, size | 13b | — |
| LeaderboardRow | rank, run, env, deltas | 20 | — |
| AnsiTheme | CLI ANSI→token renderer | 19 | — |
| CommandPalette | ⌘K actions across console | — | — |
| RunCard | bench run summary + replay | 13b | — |
| EnvManifest | reproducibility block | 13b | — |
| UsageMeter | billing quota bar | 23 | — |
| AuditLogRow | enterprise audit entry | — | — |

## Conventions

- Names: PascalCase components, `agentir-` prefix for web components if
  web components are used.
- Every component has a Storybook-style spec entry in Paper; new
  components require an artboard row here before merge.
- Tokens only — no hardcoded hex/px in component code; lint rule TBD.
