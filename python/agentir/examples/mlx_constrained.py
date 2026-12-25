#!/usr/bin/env python3
"""Constrained generation through mlx-lm's logits_processors hook.

The runnable form of the `agentir.mlx_logits` docstring: compile a
schema, wrap the mask session in `AgentIRMlxProcessor`, and let
`stream_generate` decode — every emitted token is mask-checked, then
`session.finish()` proves a complete conformant document.

Requires: `pip install agentir mlx-lm` (Apple Silicon), a HuggingFace
`tokenizer.json`, and the model weights (downloaded on first run).

Usage:

    python examples/mlx_constrained.py \
        --schema examples/tool_call.schema.json \
        --tokenizer tokenizer.json \
        [--model mlx-community/Qwen2.5-0.5B-Instruct-4bit] \
        [--max-tokens 96]
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--schema", required=True)
    ap.add_argument("--tokenizer", required=True, help="tokenizer.json path")
    ap.add_argument("--model", default="mlx-community/Qwen2.5-0.5B-Instruct-4bit")
    ap.add_argument("--prompt", default=None)
    ap.add_argument("--max-tokens", type=int, default=96)
    args = ap.parse_args()

    # Imported lazily so this file parses without the heavy deps —
    # the smoke test only needs the source to compile.
    import agentir
    from agentir.mlx_logits import AgentIRMlxProcessor
    from mlx_lm import load, stream_generate
    from mlx_lm.sample_utils import make_sampler

    schema_json = Path(args.schema).read_text()
    session = agentir.compile(schema_json, args.tokenizer)
    model, tok = load(args.model)

    instruction = args.prompt or (
        "Output only a JSON object matching this schema, nothing else: "
        + schema_json
    )
    prompt_ids = tok.apply_chat_template(
        [{"role": "user", "content": instruction}],
        add_generation_prompt=True,
    )
    proc = AgentIRMlxProcessor(session, prompt_length=len(prompt_ids))

    out_ids = [
        resp.token
        for resp in stream_generate(
            model,
            tok,
            prompt_ids,
            max_tokens=args.max_tokens,
            sampler=make_sampler(temp=0.0),
            logits_processors=[proc],
        )
    ]
    print(tok.decode(out_ids, skip_special_tokens=True))

    # The authoritative end-of-generation check: raises
    # IncompleteOutputError if generation stopped before a complete
    # document (token budget exhausted mid-schema).
    try:
        session.finish()
        print("finish: complete conformant document")
        return 0
    except agentir.IncompleteOutputError as e:
        print(f"finish: {e}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
