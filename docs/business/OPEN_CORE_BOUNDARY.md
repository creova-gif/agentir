# Open-core boundary — decision memo

**Status:** DECISION PENDING — options + evidence below; the boundary
choice is a founder call. Everything labeled *assumption* has **no
evidence yet** per moat policy.

**Why now:** moat-D (counter-positioning) blocks on this — commercial
modules can't be placed until the boundary is named. MASTER_PLAN
§7 lists "open-core compiler + paid runtime" as the default split
*and* as an open risk: XGrammar is Apache-2.0, so a free compiler is
table stakes — the paid side must be something free can't replicate.

## Inventory (what exists today, all Apache-2.0 in-repo)

| component | module | moat served |
|---|---|---|
| Schema→IR→FSM compiler, mask engine, table compiler | `crates/agentir-core` | G scale |
| `.air` artifact format + fprint-bitmask-v2 encoding | `artifact.rs`, `table.rs` | B proprietary |
| AW-IR workflow format + reference executor | `awir.rs`, `awexec.rs` | A process, B |
| Execution-evidence records (`agentir-exec/0.1`) | `awexec.rs::evidence` | C switching |
| KV-prefix cache prototype | `awexec.rs::PrefixCache` | A, G |
| CLI (`agentir compile/inspect/awir/bench`) | `agentir-cli` | all |
| Python SDK + `LogitsProcessor` surface | `agentir-py`, `logits.py` | G, F |
| MCP server | `mcp_server.py` | F network |
| Benchmark harness + committed results | `benchmarks/` | E trust |
| Dev console / playground | `site/` | E, F |

## Options

### Option A — core open / runtime + services commercial (plan default)

- **Open:** compiler, `.air` format, AW-IR executor, Python SDK, MCP,
  bench harness.
- **Commercial:** serving-stack runtime plugins (vLLM/SGLang logits
  hooks) at enterprise scale, hosted artifact registry, optimization
  services (workload-specific table tuning), support/SLA.
- **Pro:** maximizes adoption of the format (moat-B); the paid layer
  is operational value free can't self-serve.
- **Con:** runtime plugins are the actual revenue surface but Phase-4
  integration is unproven — if upstream hooks suffice, our plugin is
  thin; if they don't, we're maintaining forks (high cost either way).
- **Replication challenge:** XGrammar + vLLM's built-in structured
  output already gives "good enough" decode-time constraint free; the
  paid delta must be AW-IR-level (workflows, evidence, KV-reuse), not
  single-schema masks.

### Option B — everything open / services-only

- **Open:** all of it. **Commercial:** consulting, hosted control
  plane, support.
- **Pro:** fastest ecosystem convergence; cleanest moat-F story.
- **Con:** weakest revenue surface pre-PMF; gives away the evidence
  layer (moat-C) that is the actual switching-cost asset.
- **Replication:** trivially replicated — service businesses don't
  compound on repo assets.

### Option C — compiler open / workflow + evidence layer commercial

- **Open:** compiler, `.air`, Python SDK, MCP — the XGrammar-parity
  surface.
- **Commercial:** AW-IR execution + evidence records + artifact
  registry + audit tooling.
- **Pro:** the paid side is precisely the moats that compound (B, C) —
  competitors with free grammar libs still can't offer audit-grade
  workflow evidence; sovereign buyers pay for exactly this.
- **Con:** AW-IR adoption matters to the moat — paywalling the format
  slows the network effect it depends on; may split the community.
- **Replication:** a competitor would need the workflow format +
  executor + evidence schema — ~2 quarters of catch-up *if* AW-IR
  ships first and accumulates adopters.

### Option D — defer: keep everything open until design partners exist

- **Pro:** no premature boundary; Phase-6 gates on evidence anyway;
  boundary drawn with real buyer data beats hypothesized tiers.
- **Con:** boundary announced late feels like rug-pull to early
  adopters — the mitigation is pre-declaring *intent* even if modules
  aren't named.
- **Replication:** n/a — this is sequencing, not structure.

## Analysis

The hard constraint is structural: **constrained decoding itself is
commoditized** (XGrammar, outlines, guidance all Apache/MIT). Nothing
on the open side is the product — the product is the *verified
workflow layer above it*. That argues the paid side must contain the
evidence/lineage surface (moat-C) and enterprise runtime placement
(moat-A's decode-time hook) — i.e. **Option A for modules, Option C's
spirit for what's precious**: format and spec stay open (adoption),
but *execution + evidence at enterprise scale* is commercial.

Recommended hybrid (for the decision):

- **Open forever (spec + code):** `.air` format, AW-IR document spec,
  evidence *schema* (`agentir-exec/0.1`), compiler, reference executor,
  Python SDK, MCP server, bench harness. Formats stay open because
  lock-in comes from accumulated *data* (execution history), not
  format secrecy — and format openness is what makes artifacts
  portable, which buyers will require (remaining_risks: "must not hold
  data hostage").
- **Commercial (when built):** serving-runtime plugins with fleet
  features (batched mask compute, shared KV-prefix fabric, rollout
  controls), hosted artifact + evidence registry with retention
  policies, compliance export, SSO/audit, support.
- **Declared now, built later:** the boundary is announced in README +
  this doc before commercial code exists (Option D's sequencing
  honesty) — "core stays Apache-2.0; enterprise runtime/registry
  modules will be separately licensed."

## Pricing skeleton (placeholder — no evidence yet)

| tier | contents | price basis |
|---|---|---|
| Open | all open components above | free, Apache-2.0 |
| Team | hosted registry, evidence retention, private artifacts | per-seat or per-workflow, ~$50–200/mo assumption |
| Enterprise | runtime plugins, SSO/audit, compliance export, on-prem, SLA | annual platform fee, ~$50–150k/yr assumption (sovereign segment per moat-D hypothesis) |
| Services | workload-specific optimization, integrations | engagement |

*All numbers are assumptions pending Phase-6 design-partner
interviews; unit economics (cost per verified tool call vs retry cost
avoided) is the metric to price against — needs moat-A's runtime
placement numbers first.*

## What evidence would change this

- Design-partner interviews (moat-D acceptance): if buyers ask for the
  *compiler* on-prem but happily SaaS the registry, invert the split.
- Phase-4 spike: if vLLM/SGLang upstream hooks are insufficient, the
  runtime plugin is a fork — expensive, but also *more* defensible.
- Any competitor shipping AW-IR-equivalent workflow evidence: would
  collapse Option C's window.

## Decision checklist (founder)

1. Confirm hybrid boundary above or pick A/B/C/D.
2. Approve declaring intent in README now (pre-commercial honesty).
3. Name the design-partner persona for moat-D acceptance interviews
   (plan says: enterprise platform team running agent workloads at cost).
4. IP review before AW-IR spec freeze (register: format + canon are
   copyrightable; quotients potentially patentable — file before public
   disclosure if pursuing).

*Evidence status: options analysis only — no customer interviews,
no revenue events, no competitor response observed yet.*
