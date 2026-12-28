# Wedge conversation list — 20 names + pitch + qualification

Working doc for the demand-evidence quota (memo: `agentir-wedge-demand-evidence.md`).
Kill test: by 2027-01-08, ≥3 of 20 named builders must either ask to try the
artifact or attach a concrete cost to retry/auditability pain.

## The pitch paragraph (builder language — provable correctness, not "audit")

> Your agent emits JSON you validate after the fact — instructor retries,
> Pydantic errors, reprompt loops, and a log that can't tell you *what the
> model was actually allowed to say*. AgentIR compiles your schema into a
> deterministic mask table that constrains every token during decode — the
> model literally cannot emit an invalid shape — and the constraint envelope
> is a versioned artifact, so every run is replayable. "Why did my agent emit
> that?" becomes a question with an answer you can hand to someone.
>
> Demo: at step 0, 448 of 151,665 vocab tokens are allowed. After
> `"Monthly Recurring Revenue"`, 462. Every token the model emitted was
> checked against the envelope — 17/17 conformant, evidence record inside
> the artifact.

Show don't tell: run `agentir awir run benchmarks/workflows/metricgate-interpret.awir --replay ...` in front of them, then `agentir explain --prefix` at a mid-document position.

## The 20 names

### A. Small builders shipping agent products (wedge persona — the ones that count)

| # | Name | What they ship | Why they're the persona | Source |
|---|---|---|---|---|
| 1 | Emir & Waleed Latif | Sim Studio — open-source agent workflow GUI | Structured-output blocks, multi-step tool calling, small founding team | HN 43823096 |
| 2 | yompal (wild-card.ai) | agents.json — OpenAPI spec for LLM tool calls | Literally building the contract-between-LLM-and-API layer | HN 43243893 |
| 3 | Opper AI founders (felix089) | Task-completion API with retries/fallbacks | Their product IS the retry-loop pain — if they feel it, everyone does | HN 44570701 |
| 4 | Shaunak + Truffle AI (YC W25) | Dexto agent orchestration runtime | Ship agent plumbing for client workflows; feel conformance pain daily | HN 45734696 |
| 5 | Bhanu Teja Pachipulusu | SiteGPT, Mission Control HQ | Indie maker running agent teams in production; reachable, builds in public | github.com/pbteja1998 |
| 6 | Utkarsh Singh | Concier — proactive AI sales agent | Solo founder mid-build, Dec 2026 MRR goal — has live output-validity stakes | indiehackers post |
| 7 | Boudy de Geer | mosaiqo — agent orchestration on own hardware | Solo founder, agent loops + token-cost pain is his entire thesis | indiehackers post |
| 8 | Quentin Z. | ConsoleX AI agentic studio | Runs multi-agent product solo after team departure | indiehackers post |
| 9 | Yathartha Regmi | Kodec AI — kodec.txt agent protocol | Solo founder defining structured agent intents; POC stage | HN 44678501 |
| 10 | Cole Medin | Archon — agent that builds agents | Heavy PydanticAI user, public builder, exact persona | github.com/coleam00 |
| 11 | Akhil (Tessary) | Open-source agent reliability platform | Sees every agent failure mode; costs of bad output are his product | HN 50033189 |
| 12 | Matvey + OpenAPPA team | Deterministic guardrails for enterprise agents | Competitor-adjacent but same thesis — the "would this replace X" test | HN 49877515 |
| 13 | Antoine Zambelli | Forge — self-hosted tool-calling guardrails | Solo-built reliability layer for agentic loops (8B→99% claim); borderline persona (TI AI Director) — treat as borderline-wedge | HN 48192383 |
| 14 | Kawacu Kennedy (n3on) | Kuberna Labs — agent execution SDK | Solo, bootstrapped, open-source agent tooling, Kigali | indiehackers post |
| 15 | vex-ai-dev | Vex — agent hallucination auto-correction | Schema validation + tool-loop detection already in his stack | HN 47297895 (low signal — cold) |

### B. Framework/ecosystem voices (label honestly — channel + competitive intel, count toward 20 but not the persona test)

| # | Name | Why |
|---|---|---|
| 16 | Jason Liu (jxnlco) | instructor creator; hears retry-pain stories from every agent team he consults — a demand aggregator, not a user |
| 17 | Vaibhav Gupta | BAML founder — the status-quo alternative; the "would you switch" test |
| 18 | Samuel Colvin / PydanticAI team | The Pydantic-agent runtime — partnership or channel, not wedge |
| 19 | Rémi Louf / .txt | outlines creator — decode-time constraint is his domain; deepest technical sparring partner |
| 20 | Arthur AI team (fryz) | Guardrails-as-service — enterprise-adjacent validation voice |

### C. Warm slots — REPLACE from your network first

The cold list above is a fallback. Your Sorvex/creova/keelway orbit, YC
contacts, and anyone who has ever DM'd about agentir rank ahead of every
cold name. Target: ≥8 of the 20 conversations warm. Drop names in as they
surface; cold names are ordered best-first, swap from the bottom up.

## Qualification + questions

A conversation counts toward the 20 only if the person (a) ships an agent
feature with structured outputs today, and (b) can decide to add a
dependency. Three questions decide the kill test:

1. "Show me where your agent's output last broke schema." (real pain?)
2. "What did the retry loop cost you — tokens, latency, engineering days?"
   (concrete cost → kill-test criterion 1)
3. "Would you run this artifact against one of your workflows this week?"
   (asks to try → kill-test criterion 2)

## Sourcing channels for replacements

- HN "Show HN" agent threads — weekly crop, decision-makers reply in-thread
- instructor/PydanticAI GitHub issues — people filing validation failures
  are the pain, verbatim
- Indie Hackers "building in public" AI-agent posts — solo founders, reachable
- `#buildinpublic` agent builders on X
