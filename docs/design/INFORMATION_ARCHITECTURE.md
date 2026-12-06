# INFORMATION_ARCHITECTURE.md — AgentIR

## Surfaces

```
agentir.dev (marketing)          console.agentir.dev (app)         CLI
├── /                            ├── /login, /signup, /forgot     ├── agentir install (pip)
├── /product                     ├── /console/playground          ├── agentir doctor
├── /how-it-works                ├── /console/debugger/:artifact  ├── agentir compile
├── /benchmarks                  ├── /console/artifacts           ├── agentir bench
├── /docs (→ docs site)          ├── /console/benchmarks          ├── agentir explain
├── /pricing                     ├── /console/settings            ├── agentir export
├── /blog                        └── /console/billing             └── agentir whoami
└── /enterprise, /security, /about
```

## Console IA

```
Sidebar
├── Playground          — schema in → constrained vs free decode side-by-side
├── Mask Debugger       — pick .air artifact → step through token→FSM→mask
├── Artifacts           — library of .air files w/ lifecycle states
│   └── :artifact       — detail: states, transitions, vocab coverage, runs
├── Benchmarks          — public leaderboard + your runs
│   └── :run            — run detail: env manifest, results JSON, replay cmd
└── Settings
    ├── Profile / org / members / roles
    ├── API keys
    ├── Billing (plan, usage meter, invoices)
    ├── Integrations (vLLM, SGLang endpoints)
    └── Danger zone (export data, delete account)
```

## Roles & permissions

| Role | Playground | Artifacts | Benchmarks | Settings | Billing |
|---|---|---|---|---|---|
| Owner | ✓ | CRUD | ✓ | all | ✓ |
| Admin | ✓ | CRUD | ✓ | org, keys | view |
| Engineer | ✓ | CRUD own | ✓ | profile | — |
| Viewer | run only | read | read | profile | — |

## Navigation rules

- Console topnav mirrors sidebar sections; active state = accent-subtle bg
  + accent-ink text.
- Marketing nav: Product, How it works, Benchmarks, Docs, Pricing +
  "Start free" CTA (primary) / "Sign in" (ghost).
- Every console screen footer shows its CLI equivalent.
- Breadcrumbs on artifact/run detail pages.

## Auth flows

Email+password, Google/GitHub OAuth, SSO/SAML (Enterprise). Email
verification required before artifact sync; CLI auth via `agentir whoami`
device-code flow. Password reset = emailed link, 1h expiry. MFA optional
per-user, enforced org-wide on Enterprise.

## Onboarding

See `USER_JOURNEYS.md` J1. First-run checklist: install → doctor → compile
sample → playground run → (optional) console account. Progress persists;
dismissible but resumable.

## Offboarding

Settings → Danger zone: `agentir export` bundle download → confirm →
account deletion. 30-day soft-delete window for orgs; artifacts and run
history exportable as JSON+`.air` tarball.
