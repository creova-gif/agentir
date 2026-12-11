#!/usr/bin/env python3
"""Decode-time constraint on a real model — AgentIRLogitsProcessor e2e.

Drives `model.generate` with live AgentIR masks constraining every step.
This is the runtime-side hook (the same seam a vLLM/SGLang logits
processor uses), distinct from `awir run --model` which verifies
client-side after emission.

Usage:
    pip install transformers torch   # plus the agentir wheel
    python3 benchmarks/decode_time.py /path/to/Qwen2.5-0.5B-Instruct

Measured 2026-12-10 (M-series CPU, float32, greedy):
    constrained OUTPUT: ' {"name":"Bob","age":41,"city":"Paris"}<|endoftext|>'
    session.finish(): OK — complete doc, no pending lexeme.

FINDING→FIX: on first run, a weak-prompt control typed a wrong key
(`"response_type'`) inside a bounded string — the mask then admitted
any string-content token, so the model dead-ended at the closing quote.
`Machine::admits_string_prefix` now prunes mid-string: at candidate-
bounded positions (object keys, enum strings) the decoded prefix must
still extend ≥1 candidate, so a wrong key can never START. Re-run with
`--adversarial` (no schema in prompt): keys now come out correct
(`"name"/"age"/"city"` — pruning verified live).

FINDING (liveness, honest): the mask guarantees conformance, not
termination. Greedy decode can livelock on *legal* no-op tokens —
post-comma, the 0.5B picked `\t` (valid JSON whitespace) forever rather
than the admissible `}`. Whitespace must stay admissible (pretty-printed
output is valid), so this is a sampler concern, not a mask defect:
`finish()` reports `IncompleteOutput` honestly. Mitigation directions:
repetition penalty, or progress-prioritizing sampling among allowed
tokens.
"""

from __future__ import annotations

import json
import sys
import types

# transformers 5.27 imports scipy.optimize for detection losses; some envs
# ship a broken scipy/numpy combo — stub the name (unused for causal LM).
_fake = types.ModuleType("scipy.optimize")
_fake.linear_sum_assignment = lambda *a, **k: (_ for _ in ()).throw(NotImplementedError)
sys.modules.setdefault("scipy.optimize", _fake)

import torch  # noqa: E402
import agentir  # noqa: E402
from agentir.logits import AgentIRLogitsProcessor  # noqa: E402
from transformers import AutoModelForCausalLM, AutoTokenizer  # noqa: E402

SCHEMA = {
    "type": "object",
    "properties": {
        "name": {"type": "string"},
        "age": {"type": "integer"},
        "city": {"enum": ["Paris", "Tokyo", "NYC"]},
    },
    "required": ["name", "age", "city"],
}

PROMPT = (
    "Output a JSON object with keys name, age, city where city is one of "
    "Paris, Tokyo, NYC. Example: {\"name\":\"Alice\",\"age\":34,\"city\":\"Tokyo\"}\n"
    "Now output the JSON for: Bob, 41, Paris. JSON:"
)

# Weak prompt — the schema is NOT given; a 0.5B invents key names.
# Before prefix pruning this dead-ended mid-string; after, the mask
# forces every key onto a candidate prefix.
ADVERSARIAL_PROMPT = "Describe a person. JSON:"


def main() -> None:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    model_dir = args[0] if args else "Qwen/Qwen2.5-0.5B-Instruct"
    prompt = ADVERSARIAL_PROMPT if "--adversarial" in sys.argv else PROMPT
    tok = AutoTokenizer.from_pretrained(model_dir)
    model = AutoModelForCausalLM.from_pretrained(model_dir, dtype=torch.float32)
    model.eval()

    session = agentir.compile(json.dumps(SCHEMA), f"{model_dir}/tokenizer.json")
    assert session.vocab_size() <= model.config.vocab_size, "vocab mismatch"

    ids = tok(prompt, return_tensors="pt").input_ids
    proc = AgentIRLogitsProcessor(session, prompt_length=ids.shape[1])
    with torch.no_grad():
        out = model.generate(
            ids, logits_processor=[proc], max_new_tokens=64, do_sample=False
        )
    text = tok.decode(out[0][ids.shape[1] :])
    print("OUTPUT:", repr(text))
    session.finish()  # raises IncompleteOutputError if cut mid-lexeme
    print("finish: OK")
    doc = text.split("<|endoftext|>")[0].strip()
    parsed = json.loads(doc)
    print("valid JSON:", parsed)
    assert set(parsed) >= {"name", "age", "city"}
    assert parsed["city"] in {"Paris", "Tokyo", "NYC"}
    print("schema-conforming: OK")


if __name__ == "__main__":
    main()
