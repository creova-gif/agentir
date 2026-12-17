#!/usr/bin/env python3
"""Mask-processor wall time vs batch size — the serving-seam scaling curve.

`AgentIRBatchProcessor` is the request→session seam a vLLM/SGLang
logits plugin hooks: one independent `MaskSession` per row, each row's
mask applied to its logits row. This script drives that exact
`__call__` path over synthetic logits — mask cost is score-independent,
so random scores measure the same work a real generate does — while
each session walks a real decode trajectory (argmax of the masked
scores, fed back per row) on the real tokenizer vocabulary.

Two session paths per batch size, same as decode_time.py:
  * `--artifact=PATH.air` — precomputed mask table (the shippable path)
  * default             — `agentir.compile` live compute (the fallback)

Usage:
  python benchmarks/batch_scale.py \
      --schema examples/tool_call.schema.json \
      --tokenizer /path/to/tokenizer.json \
      [--artifact /path/to/artifact.air] \
      [--batch-sizes 1,2,4,8,16,32] [--steps 24] [--repeats 3] \
      [--out benchmarks/results/<name>.json]

Requires: agentir (maturin develop or in-place build), torch.
"""

from __future__ import annotations

import argparse
import json
import statistics
import sys
import time
from pathlib import Path

import torch

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "python"))
import agentir
from agentir.logits import AgentIRBatchProcessor


def pct(ts, p):
    s = sorted(ts)
    return s[min(len(s) - 1, int(len(s) * p / 100))]


def summarize(ts):
    return {
        "n": len(ts),
        "mean_ms": round(statistics.fmean(ts) * 1e3, 3) if ts else None,
        "p50_ms": round(pct(ts, 50) * 1e3, 3) if ts else None,
        "p95_ms": round(pct(ts, 95) * 1e3, 3) if ts else None,
        "max_ms": round(max(ts) * 1e3, 3) if ts else None,
    }


def new_sessions(schema: str, tokenizer: str, artifact: str | None, n: int):
    if artifact:
        return [agentir.session_from_artifact(artifact, tokenizer) for _ in range(n)]
    return [agentir.compile(schema, tokenizer) for _ in range(n)]


def run_batch(
    schema: str,
    tokenizer: str,
    artifact: str | None,
    batch: int,
    steps: int,
    repeats: int,
) -> dict:
    """Time `AgentIRBatchProcessor.__call__` per decode step at a fixed
    batch size. Token picks use mask_compare's deterministic walk
    policy (`allowed[(step*37+11) % len]`) — mask-legal by construction,
    reproducible across runs, and it keeps rows progressing through
    diverse machine states instead of stalling on a single repeated
    token. Completed rows leave the mask path like real serving
    (finished requests exit the batch)."""
    vocab = agentir.compile(schema, tokenizer).vocab_size()
    step_ms: list[float] = []
    completions = 0
    for _ in range(repeats):
        sessions = new_sessions(schema, tokenizer, artifact, batch)
        ids = torch.zeros((batch, 1), dtype=torch.long)  # BOS stand-in
        proc = AgentIRBatchProcessor(sessions, prompt_length=ids.shape[1])
        for step in range(steps):
            scores = torch.randn(batch, vocab)
            t0 = time.perf_counter()
            proc(ids, scores)
            step_ms.append(time.perf_counter() - t0)
            # Deterministic walk over each row's allowed set; completed
            # rows keep a filler id — they no longer consume mask work.
            nxt = []
            for sess in sessions:
                if sess.is_complete():
                    nxt.append(0)
                    continue
                allowed = sess.allowed_ids()
                nxt.append(allowed[(step * 37 + 11) % len(allowed)])
            ids = torch.cat(
                [ids, torch.tensor(nxt, dtype=torch.long).unsqueeze(1)], dim=1
            )
        completions += sum(1 for s in sessions if s.is_complete())
    return {
        "batch": batch,
        "steps_per_repeat": steps,
        "rows_completed": completions,
        "per_step": summarize(step_ms),
        "per_row_step_ms": (
            round(statistics.fmean(step_ms) * 1e3 / batch, 3) if step_ms else None
        ),
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--schema", required=True)
    ap.add_argument("--tokenizer", required=True)
    ap.add_argument("--artifact", default=None)
    ap.add_argument("--batch-sizes", default="1,2,4,8,16,32")
    ap.add_argument("--steps", type=int, default=24)
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--out", default=None)
    args = ap.parse_args()

    schema = Path(args.schema).read_text()
    sizes = [int(s) for s in args.batch_sizes.split(",")]
    path = "table" if args.artifact else "live-compile"

    print(f"batch-scale bench — {path} path, vocab from {args.tokenizer}")
    print(f"{'batch':>6} {'mean ms/step':>13} {'p95':>8} {'ms/row':>8}")
    rows = []
    for b in sizes:
        r = run_batch(
            schema, args.tokenizer, args.artifact, b, args.steps, args.repeats
        )
        rows.append(r)
        print(
            f"{b:>6} {r['per_step']['mean_ms']:>13} "
            f"{r['per_step']['p95_ms']:>8} {r['per_row_step_ms']:>8}"
        )

    result = {
        "benchmark": "batch_scale",
        "session_path": path,
        "schema": args.schema,
        "artifact": args.artifact,
        "tokenizer": args.tokenizer,
        "batch_sizes": rows,
        "env": {
            "python": sys.version.split()[0],
            "torch": torch.__version__,
            "agentir": getattr(agentir, "__version__", "in-place"),
        },
    }
    if args.out:
        Path(args.out).write_text(json.dumps(result, indent=2) + "\n")
        print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
