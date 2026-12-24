"""vLLM engine e2e for AgentIRVllmProcessor — the real serving-path check.

Runs vLLM (CPU build: `pip install vllm-cpu`) with the processor loaded
as an FQCN, decodes one request with `agentir_air` set and one without,
and verifies:

  1. the masked run emits output that parses as JSON and conforms to
     the schema's enum/required shape;
  2. the unmasked baseline is logged for comparison (not asserted —
     a lucky model may emit valid JSON unmasked).

Usage (inside a container or on a box with vllm-cpu + agentir wheel):

    python scripts/vllm_cpu_e2e.py \
        [--model Qwen/Qwen2.5-0.5B-Instruct] \
        [--schema examples/tool_call.schema.json]

The model's tokenizer.json is pulled from the same HF repo — the
artifact binds the exact vocab the engine decodes against.
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--model", default="Qwen/Qwen2.5-0.5B-Instruct")
    ap.add_argument("--schema", default="examples/tool_call.schema.json")
    ap.add_argument("--max-tokens", type=int, default=128)
    args = ap.parse_args()

    import agentir
    from huggingface_hub import hf_hub_download
    from vllm import LLM, SamplingParams

    schema_json = Path(args.schema).read_text()
    tokenizer_path = hf_hub_download(args.model, "tokenizer.json")

    with tempfile.TemporaryDirectory() as td:
        air = Path(td) / "schema.air"
        agentir.compile_artifact(schema_json, str(air))

        llm = LLM(
            model=args.model,
            logits_processors=["agentir.vllm_logits:AgentIRVllmProcessor"],
            enforce_eager=True,
            max_model_len=1024,
        )
        prompt = (
            "Extract the tool call as JSON.\nSchema: " + schema_json + "\nJSON:"
        )

        masked = llm.generate(
            [prompt],
            SamplingParams(
                temperature=0.0,
                max_tokens=args.max_tokens,
                extra_args={
                    "agentir_air": str(air),
                    "agentir_tokenizer": tokenizer_path,
                },
            ),
        )[0].outputs[0].text
        print("=== masked output ===")
        print(masked)

        base = llm.generate(
            [prompt], SamplingParams(temperature=0.0, max_tokens=args.max_tokens)
        )[0].outputs[0].text
        print("=== unmasked baseline (logged, not asserted) ===")
        print(base)

    # Conformance: parse + enum/required shape.
    doc = json.loads(masked)
    assert isinstance(doc, dict), "masked output is not a JSON object"
    assert doc.get("name") in ("search", "get_weather", "create_ticket"), doc
    assert isinstance(doc.get("arguments"), dict), doc
    assert isinstance(doc["arguments"].get("query"), str), doc
    print("PASS: masked output parses and conforms to schema shape")
    return 0


if __name__ == "__main__":
    sys.exit(main())
