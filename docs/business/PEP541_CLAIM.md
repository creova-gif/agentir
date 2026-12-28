# PEP 541 Claim — `agentir` on PyPI

Status: **drafted, ready to file**. File at
https://github.com/pypi/support/issues/new (choose "PEP 541 Request"
template). Needs the claimant's PyPI username — fill `[PYPI_USER]`.

Copy-paste body below.

---

## Package name

`agentir` — https://pypi.org/project/agentir/

## Claim type

Abandoned / name-squat placeholder.

## Justification

The project `agentir` on PyPI was registered 2025-07 (version
`0.0.0.dev0`) and contains no functional release: a single empty dev
placeholder with no source distribution, no package code, no
documentation, no repository link, and no listed author contact. It has
seen no activity since registration. Under PEP 541 criteria this is a
name-squatting/invalid registration, not an abandoned-but-real project —
there is no functionality to preserve and no users who could depend on
it.

We hold the corresponding active project:

- **Repository:** https://github.com/creova-gif/agentir — Rust workspace +
  Python package (`python/agentir`), 300+ tests, CI, documentation
- **Project maturity:** v0.1.0 release tagged [DATE], wheels built for
  5 platforms via our release pipeline
- **Name usage:** the package, CLI (`agentir`), console entry point
  (`agentir-console`), and all public docs/marketing use `agentir`
  consistently
- **crates.io:** `agentir-core` / `agentir-cli` registered by us

We attempted no-contact resolution appropriately: the package page lists
no author name or contact, so a direct email was not possible. We are
filing this claim before publishing to avoid a needless rename; in the
interim we ship wheels through a PEP 503 index on GitHub Pages so users
are unaffected while this processes.

## Contact

- PyPI username: `[PYPI_USER]`
- Email: `[EMAIL]`
- GitHub: https://github.com/creova-gif

## Intended release on transfer

`agentir 0.1.0` — the exact wheel already published on our GitHub
Release (PEP 561 typed, abi3, ships the Rust core + Python API).

---

## Filing notes (internal)

- Processing typically takes weeks; our Pages index means **we are not
  blocked on this**.
- After transfer: set `PUBLISH_PYPI=true` in repo vars → next tag
  publishes via the trusted-publishing job already in `release.yml`.
- Also register the trusted publisher on PyPI *after* ownership clears
  (PyPI → project settings → Publishing → GitHub: `creova-gif/agentir`,
  workflow `release.yml`, environment `pypi`).
