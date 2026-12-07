# SCREEN_INVENTORY.md — AgentIR

Status: `paper` = designed in Paper, `spec` = specified only, `built` =
implemented. Update this file whenever a screen ships or changes.

## Marketing (agentir.dev)

| Route | Screen | Status |
|---|---|---|
| / | Homepage (hero, mask lattice, evidence cards, how-it-works, footer) | built — `site/index.html` |
| /product | Features overview — 6 capability cards + dark CTA | built — `site/product.html` |
| /how-it-works | Compile→mask→jump explainer w/ step lattices | built — `site/how-it-works.html` |
| /benchmarks | Benchmark table + methodology cards (design-preview figures) | built — `site/benchmarks.html` |
| /docs | Docs portal — sidebar, pipeline, code samples | built — `site/docs.html` |
| /pricing | Pricing — Community/Hosted/Enterprise (preview tiers) | built — `site/pricing.html` |
| /enterprise | VPC, SSO, SLA, audit | paper (spec board) |
| /security | Trust page — data-flow diagram, controls grid | built — `site/security.html` |
| /blog, /about, /contact | Standard | spec |
| legal: /privacy, /terms | Standard | spec |

## Console (console.agentir.dev)

| Route | Screen | Status |
|---|---|---|
| /login | Sign In — SSO + email/password, workspace selector | paper |
| /signup /forgot-password | Auth | paper (spec board) |
| /verify-email, /mfa | Auth completion | paper (spec board) |
| /org/new, /invite/:token | Org creation, invites | paper (spec board) |
| /console/playground | Side-by-side constrained/unconstrained decode | paper |
| /console/debugger/:artifact | Token→FSM→mask inspector | paper |
| /console/artifacts | Library table w/ lifecycle states | paper (spec board) |
| /console/artifacts/:id | Detail: transitions, vocab, run history | paper (spec board) |
| /console/benchmarks | Leaderboard + my runs | paper (spec board) |
| /console/benchmarks/:run | Run detail, env manifest, replay | paper (spec board) |
| /console/settings | Workspace Settings — endpoints, org.yaml, members | paper |
| /console/billing | Usage & Billing — plan card, quotas, invoices | paper |
| /console/onboarding | 3-step setup — provider, endpoint, first artifact | paper |
| /console/settings/audit, /security, /deployment | Enterprise admin | paper (spec board) |

## CLI (designed surface)

| Command | Output spec | Status |
|---|---|---|
| `agentir doctor` | GPU/driver/runtime checks, fix hints | paper |
| `agentir compile` | FSM stats, artifact path, state | paper |
| `agentir bench` | validity %, token delta, latency, run save | paper |
| `agentir explain` | step → state → mask reason | paper |
| `agentir export` | bundle manifest | spec |
| `agentir whoami` | device auth flow | spec |

## Responsive

Desktop 1440/1600 artboards are canonical. Tablet (768–1023): sidebar
collapses to drawer, playground panes stack vertically. Mobile (<768):
marketing single column; console is desktop-first — mobile gets read-only
artifact/run views only (spec, pending).
