# Error contract — `agentir` CLI and MCP server

Agent-facing surfaces emit a **stable, machine-parseable error code**
so callers can branch on the failure class without matching English
text. Codes are a contract: they may gain members but never change
meaning. Report new codes in this file when you add them.

## CLI

Every fatal error line is written to stderr as:

```
[E_CODE] agentir <command>: <message>
```

Parse `^\[(E_[A-Z_]+)\]` for the code.

| Code | Class | Meaning |
|------|-------|---------|
| `E_INPUT` | input/usage | Unreadable file, malformed document, bad flag combination, tokenizer load failure, unwritable output. Fixable by the caller without retrying the same invocation. |
| `E_SCHEMA` | domain rejection | Schema or document violates the dialect/IR (compile failure, invalid prefix, non-conformant doc). |
| `E_ARTIFACT_STALE_KEY` | artifact | Compiled `.air` artifact is corrupt, or keyed by a different canonical-key/vocab than this build expects — recompile (`agentir compile --tokenizer <tokenizer.json> --mask-table-budget <N>`). |
| `E_PROVIDER` | provider | Endpoint/transport setup failure (HTTP client init, provider configuration). |
| `E_EXEC` | execution | `awir run` failed mid-execution (provider transport during the run, conformance violation at a step). |
| `E_INTERNAL` | internal | Failure that indicates a bug in AgentIR itself — report it. |

### Exit codes

| Code | Meaning |
|------|---------|
| `0` | success |
| `1` | command executed but failed (domain rejection, artifact/provider/execution failure) |
| `2` | input/usage error — bad flags, unreadable input, unwritable output. `clap` argument errors also exit 2, so `2` = "fix the invocation". |

The code tag and the exit code are orthogonal: a parse failure of an
otherwise well-formed invocation can be `E_INPUT` at exit 1. Branch on
the `E_*` code for *why*; use the exit code only for the broad
success/fail/usage split.

## MCP server (`agentir-mcp`)

Two channels, deliberately distinct:

- **Operational failures** (missing artifact, corrupt file, unwritable
  output, tokenizer I/O) **raise** — FastMCP surfaces them as MCP
  `isError` with the exception text. These are request/infra failures,
  not domain verdicts.
- **Domain rejections** (invalid schema, bad tokenizer vocabulary)
  return a success envelope `{"ok": false, "error": ..., "code": E_*,
  "path": <json-path>}` where `code` is `E_SCHEMA`, `E_TOKENIZER`, or
  `E_ARTIFACT_STALE_KEY`, and `path` locates the offending schema node
  when the compiler reports one.

An agent should treat `isError` as "retry/fix the call" and
`{"ok": false}` as "fix the schema" — a missing file must never look
like a domain rejection.

## Python API (`agentir.logits`, `agentir.mlx_logits`)

Adapter-level guards raise `ValueError` (`ndim!=1` batched tokens) or
warn (`prompt_length` unset — `UserWarning`); session errors raise the
native exceptions `SchemaError` / `TokenizerError` / `ArtifactError` /
`IncompleteOutputError`.
