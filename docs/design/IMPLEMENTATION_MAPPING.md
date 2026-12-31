# IMPLEMENTATION_MAPPING.md — AgentIR

Maps Paper artboards → routes → code components. Update on every shipped
screen. `design_version` = Paper file version/date; `impl_version` = code.

## Token pipeline

Paper tokens (76) → export CSS custom properties + JSON →
`src/design/tokens.css`, `src/design/tokens.json` (frontend TBD — see
SCREEN_INVENTORY for stack decision) → Tailwind/CSS-var mapping per
`DESIGN_SYSTEM.md`.

## Screen → route → components

| Paper section (p-5-0) | Route | Components | Status |
|---|---|---|---|
| Playground (`PG-*` frames) | /console/playground | AppShell, SidebarNav, TokenStream, MetricTile, SchemaPicker | **functional** — `ui/playground.html` + `python/agentir/console.py` (`agentir-console`): validate/compile/decode APIs run live against agentir-core; D16–D19 landed 2026-12-24 (`?schema=` share links, compile→`debugger.html?air=` handoff, auto-run with saved tokenizer, instrument-dark decode pane, labeled fields, 16px stream); unconstrained side-by-side comparison still pending a model endpoint |
| Mask Debugger (`MD-*` frames) | /console/debugger/:artifact | FsmStatePanel, CandidateMask, TokenTimeline, AnsiHint | **functional** — `ui/debugger.html` + `/api/trace` (per-step chosen token, allow/block counts, mask state, `?air=` deep link); D18/D19 landed 2026-12-24 (instrument-dark panels, labeled fields, 16px stream). D18's "schema position / lookahead depth" inspector fields are **not exposed by `MaskSession`** — the inspector shows `state_class` + mask source (table/live) instead; deeper introspection would need a session API addition or `agentir explain` |
| Run detail (p-5-0 `a28X`) | /console/benchmarks/:run | MetricTile, KvList, EnvManifest | **functional** — `ui/run.html? id=` reads `artifacts/runs.jsonl` via `/api/runs`; env manifest recorded per run since 2026-12-24 (older runs show an honest "not recorded" note); re-trace handoff to debugger for .air runs |
| CLI (`YW-0`, `Z0-0`) | agentir CLI | `mod theme` in `crates/agentir-cli/src/main.rs` — ANSI semantics (green ✓/red ✗/amber ! →/dim), `NO_COLOR`+`TERM=dumb`+pipe detection, separate stdout/stderr TTY detection; `[E_*]` tags red; `status READY — N checks`; amber `compiled →`/`exported →`/`evidence →` action lines; `whoami` + `export` commands added for the Paper command surface | **built** |
| Homepage (`MKT-*` frames, `1CC-0`, p-6-0) | / | `site/index.html` + `site/assets/{tokens,site}.css`, `site/assets/site.js` (MarketingNav, Hero, MaskLatticeDivider, EvidenceCard×3, HowItWorks×3, SiteFooter) | built (static HTML/CSS/JS, no framework) |
| Features (`1CN-0`, p-6-0) | /product | `site/product.html` — PageHero, FeatureCard×6, DarkCtaPanel, MiniLattice | built |
| Benchmarks (`1CO-0`, p-6-0) | /benchmarks | `site/benchmarks.html` — BenchTable, MetaCard×3, NotePanel (figures are design-preview placeholders per artboard) | built |
| Docs & Tech (`1U9-0`, p-6-0) | /docs | `site/docs.html` — DocsTopbar, DocsSidebar, Pipeline, CodeBlock, IntegrationCard | built |
| Security (`1UA-0`, p-6-0) | /security | `site/security.html` — SecCards, ControlGrid, FlowPanel | built |
| How it works (spec board `1CD-0`) | /how-it-works | `site/how-it-works.html` — StepCard×3 + StepLattice | built (spec-board fidelity, no dedicated artboard) |
| Pricing (spec board `1CD-0`) | /pricing | `site/pricing.html` — PriceCard×3 (preview tiers; design had no pricing artboard) | built (preview) |
| Pricing (`125-0`/`128-0`/`137-0`, p-7-0) | /pricing | PlanCard, FeatureList, CommercialJourney | design only — superseded by `site/pricing.html` preview pending real packaging |
| Enterprise (`1CD-0` spec board) | /enterprise | `site/enterprise.html` — PageHero, EntGrid (4 FeatureCards), SplitSection, DarkCtaPanel | built (spec-board fidelity, no dedicated artboard) |
| About / Blog / Contact (spec) | /about, /blog, /contact | `site/about.html`, `site/blog.html`, `site/contact.html` — `site/assets/pages.css` (Prose, PostList, Form, Split) | built |
| Legal (spec) | /privacy, /terms | `site/privacy.html`, `site/terms.html` — Legal prose layout | built |
| Brand kit (p-3-0 artboards 67-0/9E-0/CC-0/DH-0/1CH-0) | /brand/* | `brand/` — index, logo.html, system.html, applications.html + `brand/assets/brand.css` | built (HTML boards; Paper remains visual source) |
| Billing (`1CM-0`, p-5-0, 1440×900) | /console/billing | `ui/billing.html` — PlanCard, QuotaMeter, InvoiceTable | built — mirrors Paper `1CM-0` |
| Onboarding (p-5-0) | /console/onboarding | `ui/onboarding.html` — 3-step setup (provider, endpoint, first artifact) | built |
| Console shell (p-5-0) | /console/* | `ui/` — `assets/console.css` + login, playground, debugger, artifacts, artifact, benchmarks, settings | playground, artifacts (list+detail), debugger, benchmarks functional via `agentir-console` (local server, real API); login/settings/billing/onboarding labeled design previews with controls disabled |
| Audit Log (`a295`, p-5-0) | /console/audit | `ui/audit.html` — AuditBar, FilterChips, AuditTable, CSV export | **functional** — `GET /api/audit` reads `artifacts/audit.jsonl`, written by compile/import/delete/clear/decode/trace handlers (actor `local`, source `console`, client IP); sidebar + chip filters; hosted-phase auth/SSO events honestly absent |
| Security & Deployment (`a296`, p-5-0) | /console/security | `ui/security.html` — DeployCards, SecGrid, MfaPolicy | **built** — local deployment card + loopback rule + artifacts dir are real (`/api/config`, `location.host`); SSO/MFA/VPC rendered as disabled hosted-phase previews |
| Members & Roles (spec `1CB-0`) | /console/settings/members | `ui/members.html` — MembersTable, RoleMatrix, InvitePreview | **functional** — real `local` actor row, artifact count + dir from `/api/config` + `/api/artifacts`; org roles/invite/SCIM marked hosted-phase |
| API & Integrations (spec `1CA-0`) | /console/settings/api | `ui/apikeys.html` — KeysPreview, EndpointProbe, BackendSlots, McpCard | **functional** — `POST /api/check-endpoint` performs a real HTTP GET (status + latency); grammar-backend slots name real in-tree processors (`vllm_logits`/`sglang_grammar`/`mlx_logits`); scoped keys honestly hosted-phase |
| What's New (spec `1CA-0`) | /console/settings/whatsnew | `ui/whatsnew.html` — ReleaseNav, GroupBadges | **functional** — `GET /api/changelog` parses the install's real `CHANGELOG.md` (packaged inside the wheel) |
| Governance (spec `1CB-0`) | /console/settings/governance | `ui/governance.html` — ResidencyCard, RetentionTable, ExportTable | **functional** — retention caps (200 runs / 1,000 audit) match the code; export rows are live links (`/api/export`, `/api/audit`); signed exports/SLA marked hosted-phase |
| Auth flows (`a290`–`a294`, p-5-0) | /signup /recover /verify /org/new /invite | `ui/signup.html`, `ui/recover.html`, `ui/verify.html`, `ui/org-new.html`, `ui/invite.html` — AuthWrap, Card, ScreenIcon, CodeBoxes, SegChips, InviteKv | built — honest design previews (disabled controls + `notice--warn`), matching Paper artboards |
| Handoff/QA (p-8-0) | n/a | TokenExporter spec | design only |

## Non-screen boards (audit 2026-12-28)

Paper boards that are spec/asset kits rather than implementable screens:

| Board | Page | Kind | Status |
|---|---|---|---|
| Spec — Responsive, Motion & A11y (`1CG-0`) | p-8-0 | spec | built — breakpoints normalized to spec stops 768/1024/1280 (2026-12-31) |
| RS-01 — Mobile Marketing · 390px (`a723`) | p-8-0 | responsive spec | built — hamburger → 272px sheet (links + Sign in + Start free), hero clamps 72→40→30, CTAs full-width, cards stack, footer wraps; `site.js` injects menu on all pages |
| RS-02 — Console Tablet · 768–1024 (`a724`) | p-8-0 | responsive spec | built — `.tabs` → 272px drawer over 42%-ink scrim, 200ms slide, ×/scrim/Esc dismiss; tables → labeled card lists ≤768 via auto `data-label` stamping |
| RS-03 — Mobile Read-Only Views (`a725`) | p-8-0 | responsive spec | built — detail pages read-only ≤1024: `data-desktop-only` controls removed + `notice--warn` banner states it; metrics 2×2; manifests as key-value lists |
| RS-04 — Desktop-Only & Matrix (`a726`) | p-8-0 | responsive spec | built — playground/debugger `[data-workbench]` hidden ≤1024, replaced by stated `.bench-note` card; three stops only |
| SM-00..03 social studio (`a59W`/`a5D8`/`a5G0`/`a5HR`) | PaD | asset kit | `site/assets/og.png` produced; post masters/carousel/release graphics not yet rendered as files |
| GH-00..01 GitHub kit (`a5M5`/`a5ON`) | PaE | asset kit | repo social-preview image not uploaded in repo settings (1280×640 upload is a manual repo-settings step); release/community cards not produced |
| BA-00..01 brand applications (`a6LM`/`a6O9`) | PaI | asset kit | stationery + deck masters exist in Paper only; no partner/investor deck produced |
| Pages p-1/p-2/Pa9–PaC/PaF–PaH | — | cover/research/labs/editorial/wallpapers/events | creative boards — no code deliverable |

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
cli/src/output/  — landed as `mod theme` inside crates/agentir-cli/src/main.rs
                 (theme.rs/render.rs split deferred until output grows)
```

## Version tracking

| Surface | design_version | impl_version | discrepancies |
|---|---|---|---|
| Tokens | Paper v1.0 (76) | `ui/assets/console.css` + `site/assets/tokens.css` | none yet |
| Playground | Paper v1.0 | `ui/playground.html` | keyboard: ⌘⏎ run, Esc cancel, ⌘K nav; abort-able decodes; tokenizer validated on blur via `/api/check-tokenizer` |
| Debugger | Paper v1.0 | `ui/debugger.html` | lattice shows blocked-token samples (bounded); schema-position/lookahead-depth still not exposed by MaskSession |
| CLI theme | Paper v1.0 | `crates/agentir-cli` `mod theme` | bench keeps plain stat table (data output); `agentir explain` glyph on the verdict line only; stdout/stderr TTY detected separately so piped binary output is never polluted |
| Marketing home | Paper v1.0 | — | — |
| Pricing | Paper v1.0 | — | — |

Fill `impl_version` when code lands; log every visual/behavioral delta in
`DESIGN_QA.md`.
