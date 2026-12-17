#!/usr/bin/env python3
"""Serving-path integration on a real runtime: AgentIR mask applied
through mlx-lm's `logits_processors` hook during live generation.

mlx-lm IS the serving runtime on Apple Silicon — `stream_generate`/
`generate_step` is the same decode path `mlx_lm.server` wraps for its
OpenAI-compatible API. This bench loads real weights, decodes with
the AgentIR mask constraining every step, and verifies the output
conforms to the schema — the "logits hook inside the runtime" gate.

Usage:

    PYTHONPATH=python python3 benchmarks/mlx_serve.py \
        --schema schema.json --tokenizer tokenizer.json \
        [--model mlx-community/Qwen2.5-0.5B-Instruct-4bit] \
        [--max-tokens 64] [--baseline]
"""

import argparse
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "python"))

import agentir  # noqa: E402
from agentir.mlx_logits import AgentIRMlxProcessor  # noqa: E402
from mlx_lm import stream_generate  # noqa: E402
from mlx_lm.sample_utils import make_sampler  # noqa: E402


def run(model, tokenizer, prompt_ids, session, max_tokens, timed):

    proc = AgentIRMlxProcessor(session, prompt_length=len(prompt_ids))
    out_ids, t0 = [], time.perf_counter()
    for resp in stream_generate(
        model,
        tokenizer,
        prompt_ids,
        max_tokens=max_tokens,
        sampler=make_sampler(temp=0.0),
        logits_processors=[proc],
    ):
        out_ids.append(resp.token)
    wall_s = time.perf_counter() - t0
    return out_ids, wall_s, timed["mask_s"], proc


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--schema", required=True)
    ap.add_argument("--tokenizer", required=True, help="tokenizer.json path")
    ap.add_argument(
        "--model", default="mlx-community/Qwen2.5-0.5B-Instruct-4bit"
    )
    ap.add_argument(
        "--artifact",
        default=None,
        help=".air with precomputed mask table (serving path; "
        "omit for the live-compile session)",
    )
    ap.add_argument("--max-tokens", type=int, default=64)
    ap.add_argument(
        "--baseline", action="store_true", help="also run unconstrained"
    )
    ap.add_argument("--prompt", default=None)
    ap.add_argument("--out", default=None, help="write JSON results here")
    args = ap.parse_args()

    from mlx_lm import load

    schema = Path(args.schema).read_text()
    model, tok = load(args.model)
    if args.artifact:
        session = agentir.session_from_artifact(args.artifact, args.tokenizer)
        session_path = "table"
    else:
        session = agentir.compile(schema, args.tokenizer)
        session_path = "live"

    instruction = args.prompt or (
        "Output only a JSON object matching this schema, nothing else: "
        + schema
    )
    messages = [{"role": "user", "content": instruction}]
    prompt_ids = tok.apply_chat_template(
        messages, add_generation_prompt=True
    )

    # Time the mask inside the processor separately from decode.
    timed = {"mask_s": 0.0}
    orig_call = AgentIRMlxProcessor.__call__

    def timing_call(self, tokens, logits):
        t0 = time.perf_counter()
        out = orig_call(self, tokens, logits)
        timed["mask_s"] += time.perf_counter() - t0
        return out

    AgentIRMlxProcessor.__call__ = timing_call
    try:
        out_ids, wall_s, mask_s, _proc = run(
            model, tok, prompt_ids, session, args.max_tokens, timed
        )
    finally:
        AgentIRMlxProcessor.__call__ = orig_call

    text = tok.decode(out_ids, skip_special_tokens=True)
    try:
        parsed = json.loads(text)
        json_ok = True
    except json.JSONDecodeError:
        parsed, json_ok = None, False
    try:
        session.finish()
        finish_ok = "ok"
    except Exception as e:  # IncompleteOutputError etc.
        finish_ok = f"{type(e).__name__}: {e}"

    result = {
        "benchmark": "mlx_serve",
        "session_path": session_path,
        "model": args.model,
        "tokens": len(out_ids),
        "wall_s": round(wall_s, 3),
        "mask_s": round(mask_s, 3),
        "mask_overhead_pct": round(100.0 * mask_s / wall_s, 2)
        if wall_s
        else None,
        "output": text,
        "json_parses": json_ok,
        "finish": finish_ok if isinstance(finish_ok, str) else "ok",
        "live_computes": session.live_computes(),
        "table_hits": session.table_hits(),
    }
    if args.baseline:
        t0 = time.perf_counter()
        for _ in stream_generate(
            model,
            tok,
            prompt_ids,
            max_tokens=args.max_tokens,
            sampler=make_sampler(temp=0.0),
        ):
            pass
        result["baseline_wall_s"] = round(time.perf_counter() - t0, 3)

    print(json.dumps(result, indent=2))
    if args.out:
        Path(args.out).write_text(json.dumps(result, indent=2) + "\n")
    return 0 if json_ok and finish_ok == "ok" else 1


if __name__ == "__main__":
    sys.exit(main())
