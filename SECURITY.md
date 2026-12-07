# Security Policy

## Reporting a vulnerability

Please report security issues privately to the maintainers via GitHub
private vulnerability reporting on this repository, or by opening a
draft security advisory. Do not file public issues for exploitable
bugs.

We aim to acknowledge reports within 2 business days and will publish
a postmortem for confirmed issues.

## Scope

In scope: the `agentir` CLI, `agentir-core` compiler/mask engine,
`.air` artifact parsing, PyO3 bindings, Python package, MCP server,
and the marketing/docs site.

Out of scope: third-party inference runtimes (vLLM, SGLang, HF
transformers) — report those upstream.

## What AgentIR does with your data

- The compiler is local-first: schemas, artifacts, and tokenizers are
  processed on your machine.
- `.air` artifacts contain schema-derived mask tables — no prompt
  text, no model outputs, no user data.
- The hosted console (when available) stores artifacts and workspace
  config only; inference traffic never transits it.

See `docs/THREAT_MODEL.md` for the full threat model.
