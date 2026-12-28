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
| /enterprise | VPC, SSO, SLA, audit | built — `site/enterprise.html` |
| /security | Trust page — data-flow diagram, controls grid | built — `site/security.html` |
| /about | Company/misson page — why, principles, working style | built — `site/about.html` |
| /blog | Post index — dated entries, tags; unpublished titles marked Draft | built — `site/blog.html` |
| /blog/air-artifact-format | Post — .air v1 envelope field walkthrough (cites ARTIFACT.md) | built — `site/blog/air-artifact-format.html` |
| /contact | Contact — channel directory + form | built — `site/contact.html` |
| legal: /privacy, /terms | Privacy policy, terms of service | built — `site/privacy.html`, `site/terms.html` |
| /compare | Capability matrix — vs JSON mode / retry loops / runtime grammars + measured xgrammar table | built — `site/compare.html` |
| /llms.txt | LLM-readable site manifest (product facts, CLI, links) | built — `site/llms.txt` |
| /brand/* | Brand kit boards — logo system, color/type, applications | built — `brand/` (HTML boards, Paper p-3-0 is visual source) |

## Console (console.agentir.dev)

| Route | Screen | Status |
|---|---|---|
| /login | Sign In — SSO + email/password | built — `ui/login.html` (preview) |
| /signup | Sign Up — GitHub + email/password, terms | built — `ui/signup.html` (preview, Paper a290) |
| /forgot-password | Account recovery + sent state | built — `ui/recover.html` (preview, Paper a291) |
| /verify-email, /mfa | 6-digit code + MFA setup card | built — `ui/verify.html` (preview, Paper a292) |
| /org/new | Org creation — name, slug, deployment pick | built — `ui/org-new.html` (preview, Paper a293) |
| /invite/:token | Invite acceptance — org/role/expiry card | built — `ui/invite.html` (preview, Paper a294) |
| /console/playground | Side-by-side constrained/unconstrained decode | built — `ui/playground.html` |
| /console/debugger/:artifact | Token→FSM→mask inspector | built — `ui/debugger.html` |
| /console/artifacts | Library table w/ lifecycle states | built — `ui/artifacts.html` |
| /console/artifacts/:id | Detail: transitions, vocab, run history | built — `ui/artifact.html` |
| /console/benchmarks | Leaderboard + my runs | built — `ui/benchmarks.html` |
| /console/benchmarks/:run | Run detail, env manifest, replay | built — `ui/run.html` (`?id=` deep link, env manifest panel) |
| /console/settings | Settings — tokenizer default, env manifest, run-log mgmt (local); workspace/org is hosted-phase | built — `ui/settings.html` (live `/api/config` + `/api/clear-runs`) |
| /console/billing | Usage — run-log aggregates, per-artifact table, recent runs (billing is hosted-phase) | built — `ui/billing.html` (live `/api/runs`) |
| /console/onboarding | 4-step first-run checklist — artifact, tokenizer, decode, debugger (live API checks) | built — `ui/onboarding.html` |
| /console/audit | Audit log — real local event trail (audit.jsonl) | built — `ui/audit.html` + `GET /api/audit` (Paper a295) |
| /console/security | Security & deployment — real local facts + hosted-phase previews | built — `ui/security.html` (Paper a296) |
| /console/settings/members | Members & roles — real local actor; org roles/invites hosted-phase | built — `ui/members.html` (spec 1CB) |
| /console/settings/api | API keys (hosted-phase) + integrations — real endpoint health probes, grammar-backend slots | built — `ui/apikeys.html` + `POST /api/check-endpoint` (spec 1CA) |
| /console/settings/whatsnew | What's new — this install's CHANGELOG.md | built — `ui/whatsnew.html` + `GET /api/changelog` (spec 1CA) |
| /console/settings/governance | Data governance + support/compliance — real retention caps + export surfaces | built — `ui/governance.html` (spec 1CB) |

## CLI (designed surface)

| Command | Output spec | Status |
|---|---|---|
| `agentir doctor` | GPU/driver/runtime checks, fix hints | built — themed output (`✓`/`✗` per check, `status READY/FAIL — N checks`), dim metadata |
| `agentir compile` | FSM stats, artifact path, state | built — amber `compiled → path (bytes, dialect) · artifact: DRAFT`, dim mask-table stats |
| `agentir bench` | validity %, token delta, latency, run save | built — stat table (values plain; `--json` for machines) |
| `agentir explain` | step → state → mask reason | built — `✓ ALLOWED` green / `✗ BLOCKED` red |
| `agentir export` | bundle manifest | built — `agentir export --artifacts DIR -o out.tar.gz` (console `/api/export` parity) |
| `agentir whoami` | device auth flow | built — honest local identity (`local — CLI needs no account`); device auth is hosted-phase |

## Responsive

Desktop 1440/1600 artboards are canonical. Tablet (768–1023): sidebar
collapses to drawer, playground panes stack vertically. Mobile (<768):
marketing single column; console is desktop-first — mobile gets read-only
artifact/run views: `.panel`/`.card` scroll `overflow-x` so wide tables
read instead of clipping (implemented in `console.css`; dedicated mobile
layouts remain spec-pending).
