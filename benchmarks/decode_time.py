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

FINDING→FIX (soundness): what looked like a whitespace "livelock" was a
dead state. After `"city": "Paris",` all declared fields were used; the
mask admitted `,` at ObjNext unconditionally, stepping into
ObjKeyOrEnd{allow_close:false} with zero candidates — only whitespace
remained legal, so greedy decode starved on `\t` until budget end. The
comma is now gated on remaining declared fields (`feed` errors, `allowed`
omits it), so the model emits `}` directly. Post-fix adversarial runs
complete with `finish: OK` and schema-conforming output.

Session paths: `--artifact=PATH.air` loads a precomputed mask table
(table hits — the shippable path; measured 0.4-3% of decode, clean
runs 0.4%). Default `agentir.compile` is a live-compile session: EVERY
state runs an O(vocab) compute_mask (measured 22% of decode, ~58ms/step
at 151k) — the fallback path, kept for contrast.

Mitigation knobs shipped with the processor for remaining liveness gaps
(conformance is guaranteed; termination is not):
    --progress-bias=N  subtract N logits from whitespace-only tokens at
                       clean (between-lexeme) states, pre-mask
    --strict           mask vacuous whitespace-only tokens at clean
                       states entirely (every token must progress)
    --save-trace=PATH  write the exact emitted document substring to
                       PATH (batch: PATH-row{i}.txt) — replay-verify
                       with `agentir awir run --replay`
Both rely on `MaskSession.vacuous_ids()` (agentir-py). Note the mask
releases once `is_complete()` — post-document tokens (EOS, a second
document) are outside its scope by design.
"""

from __future__ import annotations

import json
import sys
import time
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

# Batch>1 check: same schema, two prompts with distinct correct answers —
# each row gets an independent MaskSession via AgentIRBatchProcessor.
class _TimedProc:
    """Times each logits-processor call → live mask overhead per step.

    moat-G's acceptance threshold (<2% of decode step) is evidenced by
    microbenchmarks vs xgrammar; this measures it under a real generate:
    processor wall-time / generate wall-time."""

    def __init__(self, inner):
        self._inner = inner
        self.total_s = 0.0
        self.calls = 0

    def __call__(self, input_ids, scores):
        t0 = time.perf_counter()
        out = self._inner(input_ids, scores)
        self.total_s += time.perf_counter() - t0
        self.calls += 1
        return out


def _report_overhead(timed: _TimedProc, decode_s: float) -> None:
    if timed.calls:
        print(
            f"mask overhead: {timed.calls} steps, "
            f"{timed.total_s * 1e3:.1f}ms mask total "
            f"({timed.total_s / timed.calls * 1e3:.2f}ms/step) vs "
            f"{decode_s * 1e3:.0f}ms decode — "
            f"{timed.total_s / decode_s * 100:.1f}% of decode time"
        )


BATCH_PROMPTS = [
    "Output a JSON object with keys name, age, city where city is one of "
    "Paris, Tokyo, NYC. Now output the JSON for: Bob, 41, Paris. JSON:",
    "Output a JSON object with keys name, age, city where city is one of "
    "Paris, Tokyo, NYC. Now output the JSON for: Zed, 9, Tokyo. JSON:",
]


def batch_main(model_dir: str, progress_bias: float, strict: bool) -> None:
    from agentir.logits import AgentIRBatchProcessor

    tok = AutoTokenizer.from_pretrained(model_dir)
    tok.padding_side = "left"  # decoder-only batching pads left
    tok.pad_token = tok.pad_token or tok.eos_token
    model = AutoModelForCausalLM.from_pretrained(model_dir, dtype=torch.float32)
    model.eval()

    sessions = [_session(model_dir) for _ in BATCH_PROMPTS]
    enc = tok(BATCH_PROMPTS, return_tensors="pt", padding=True)
    ids, attn = enc.input_ids, enc.attention_mask
    proc = AgentIRBatchProcessor(
        sessions,
        prompt_length=ids.shape[1],
        progress_bias=progress_bias,
        strict_progress=strict,
    )
    timed = _TimedProc(proc)
    with torch.no_grad():
        t0 = time.perf_counter()
        out = model.generate(
            ids,
            attention_mask=attn,
            logits_processor=[timed],
            max_new_tokens=48,
            do_sample=False,
        )
        decode_s = time.perf_counter() - t0
    _report_overhead(timed, decode_s)
    save = next((a for a in sys.argv if a.startswith("--save-trace=")), None)
    for row, (sess, seq) in enumerate(zip(sessions, out)):
        text = tok.decode(seq[ids.shape[1] :])
        print(f"ROW {row} OUTPUT:", repr(text))
        sess.finish()
        raw = text.split("<|endoftext|>")[0]
        parsed, end = json.JSONDecoder().raw_decode(raw.lstrip())
        lead = len(raw) - len(raw.lstrip())
        print(f"ROW {row} finish: OK — parsed {parsed}")
        if save:
            path = save.split("=", 1)[1]
            stem, dot, ext = path.rpartition(".")
            out_p = f"{stem}-row{row}.{ext}" if dot else f"{path}-row{row}"
            with open(out_p, "w") as f:
                f.write(raw[: lead + end])
            print(f"ROW {row} trace saved: {out_p}")
        assert set(parsed) >= {"name", "age", "city"}
        assert parsed["city"] in {"Paris", "Tokyo", "NYC"}
    print("batch>1: all rows conforming, independent sessions")


def _session(model_dir: str):
    """`--artifact=PATH.air` → table-backed session; else live compile."""
    flag = next((a for a in sys.argv if a.startswith("--artifact=")), None)
    if flag:
        path = flag.split("=", 1)[1]
        return agentir.session_from_artifact(path, f"{model_dir}/tokenizer.json")
    return agentir.compile(json.dumps(SCHEMA), f"{model_dir}/tokenizer.json")


def main() -> None:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    model_dir = args[0] if args else "Qwen/Qwen2.5-0.5B-Instruct"
    prompt = ADVERSARIAL_PROMPT if "--adversarial" in sys.argv else PROMPT
    bias_flag = next((a for a in sys.argv if a.startswith("--progress-bias")), None)
    progress_bias = float(bias_flag.split("=")[1]) if bias_flag else 0.0
    strict = "--strict" in sys.argv
    if "--batch" in sys.argv:
        batch_main(model_dir, progress_bias, strict)
        return

    tok = AutoTokenizer.from_pretrained(model_dir)
    model = AutoModelForCausalLM.from_pretrained(model_dir, dtype=torch.float32)
    model.eval()

    session = _session(model_dir)
    assert session.vocab_size() <= model.config.vocab_size, "vocab mismatch"

    ids = tok(prompt, return_tensors="pt").input_ids
    proc = AgentIRLogitsProcessor(
        session,
        prompt_length=ids.shape[1],
        progress_bias=progress_bias,
        strict_progress=strict,
    )
    timed = _TimedProc(proc)
    with torch.no_grad():
        t0 = time.perf_counter()
        out = model.generate(
            ids, logits_processor=[timed], max_new_tokens=64, do_sample=False
        )
        decode_s = time.perf_counter() - t0
    _report_overhead(timed, decode_s)
    text = tok.decode(out[0][ids.shape[1] :])
    print("OUTPUT:", repr(text))
    session.finish()  # raises IncompleteOutputError if cut mid-lexeme
    print("finish: OK")
    # the model may keep generating after the document closes (mask
    # releases at complete) — parse just the first JSON document
    raw = text.split("<|endoftext|>")[0]
    parsed, end = json.JSONDecoder().raw_decode(raw.lstrip())
    lead = len(raw) - len(raw.lstrip())
    emitted_doc = raw[: lead + end]  # exact emitted substring, ws intact
    print("valid JSON:", parsed)
    assert set(parsed) >= {"name", "age", "city"}
    assert parsed["city"] in {"Paris", "Tokyo", "NYC"}
    print("schema-conforming: OK")

    save = next((a for a in sys.argv if a.startswith("--save-trace=")), None)
    if save:
        path = save.split("=", 1)[1]
        with open(path, "w") as f:
            f.write(emitted_doc)
        print(f"trace saved: {path} ({len(emitted_doc)} chars) — replay-verify with `agentir awir run --replay`")


if __name__ == "__main__":
    main()
