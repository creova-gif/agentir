"""Constrained generation through vLLM's custom-logits-processor hook.

Requires: `pip install agentir vllm` (a wheel built from this repo;
vLLM needs a CUDA or CPU build — `VLLM_TARGET_DEVICE=cpu` covers
CI/dev boxes), a HuggingFace `tokenizer.json` for the model, and a
compiled `.air` artifact (`agentir compile`).

Usage:

    python examples/vllm_constrained.py \
        --schema examples/tool_call.schema.json \
        --tokenizer tokenizer.json \
        --air out.air \
        [--model Qwen/Qwen2.5-0.5B-Instruct] \
        [--max-tokens 96]

The processor loads as an FQCN string — vLLM imports it at engine
init, no fork or patch of vLLM required.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--schema", required=True)
    ap.add_argument("--tokenizer", required=True, help="tokenizer.json path")
    ap.add_argument("--air", default="out.air", help="compiled .air path")
    ap.add_argument("--model", default="Qwen/Qwen2.5-0.5B-Instruct")
    ap.add_argument("--prompt", default=None)
    ap.add_argument("--max-tokens", type=int, default=96)
    args = ap.parse_args()

    if not Path(args.air).exists():
        # Compile lazily so the example is self-contained.
        subprocess.run(
            [
                "agentir",
                "compile",
                args.schema,
                "--tokenizer",
                args.tokenizer,
                "--mask-table-budget",
                "2000",
                "-o",
                args.air,
            ],
            check=True,
        )

    from vllm import LLM, SamplingParams

    schema_json = Path(args.schema).read_text()
    instruction = args.prompt or (
        "Output only a JSON object matching this schema, nothing else: "
        + schema_json
    )

    llm = LLM(
        model=args.model,
        logits_processors=["agentir.vllm_logits:AgentIRVllmProcessor"],
        enforce_eager=True,
    )
    sp = SamplingParams(
        temperature=0.0,
        max_tokens=args.max_tokens,
        extra_args={
            "agentir_air": str(Path(args.air).resolve()),
            "agentir_tokenizer": str(Path(args.tokenizer).resolve()),
        },
    )
    out = llm.generate([instruction], sp)[0]
    print(out.outputs[0].text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
