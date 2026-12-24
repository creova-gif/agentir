#!/usr/bin/env python3
"""AgentIR vs XGrammar vs LLGuidance — per-step constrained-decoding latency.

Both systems run a GREEDY constrained-generation trajectory over the
same schema and same tokenizer: at each step they materialize the
allowed-token bitmask, pick a deterministic token (shared ranking
policy below), and advance. Per-step wall time includes Python binding
overhead for both sides — the metric is end-to-end per-step cost as an
integrator experiences it, not raw kernel time.

Trajectory policy (identical for both): prefer closers `}` `]` `"`,
then shortest token text, then lowest id — biased toward reaching an
accept state quickly. Both sides must produce schema-valid documents;
steps completed and finish() success are reported.

Compile/init costs are reported separately (one-time, amortized).

Usage:
  python benchmarks/mask_compare.py \
      --schema examples/tool_call.schema.json \
      --tokenizer /path/to/tokenizer.json \
      --max-steps 512 --repeats 5 --out benchmarks/results/<name>.json

Requires: agentir (maturin develop), xgrammar, llguidance,
transformers, tokenizers, torch, numpy.
"""

import argparse
import json
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from env_manifest import env_manifest


def pct(ts, p):
    if not ts:
        return None
    s = sorted(ts)
    return s[min(len(s) - 1, int(len(s) * p / 100))]


def summarize(ts):
    # ts entries are seconds (perf_counter_ns / 1e9)
    return {
        "n": len(ts),
        "mean_us": round(statistics.fmean(ts) * 1e6, 3) if ts else None,
        "p50_us": round(pct(ts, 50) * 1e6, 3) if ts else None,
        "p95_us": round(pct(ts, 95) * 1e6, 3) if ts else None,
        "p99_us": round(pct(ts, 99) * 1e6, 3) if ts else None,
        "max_us": round(max(ts) * 1e6, 3) if ts else None,
    }


def rank_key(tok, tid):
    """Greedy deterministic pick: closers first, then short, then low id."""
    text = tok.id_to_token(tid) or ""
    text = text.replace("▁", " ")
    closers = {"}": 0, "]": 1, '"': 2}
    if text in closers:
        rank = closers[text]
    elif text.startswith(("{", "[")):
        rank = 4
    else:
        rank = 3
    return (rank, len(text), tid)


def pick_greedy(tok, allowed):
    return min(allowed, key=lambda i: rank_key(tok, i))


def pick_walk(step, allowed):
    """Deterministic pseudo-random walk — diverse FSM states, no
    completion bias. Mask-legal by construction (picks only from the
    allowed set), so the FSM always has a continuation.

    NOTE: this policy deliberately explores adversarial states (escape
    sequences inside constrained strings, dead prefixes) that real
    model output almost never produces — it is a worst-case coverage
    probe, not a realistic-traffic model. See RESULTS.md."""
    return allowed[(step * 37 + 11) % len(allowed)]


def bench_agentir(schema_src, tok_path, hf_tok, max_steps, repeats,
                  artifact=None, policy="walk"):
    import agentir
    import numpy as np

    def open_session():
        if artifact:
            return agentir.session_from_artifact(artifact, tok_path)
        return agentir.compile(schema_src, tok_path)

    t0 = time.perf_counter()
    sess = open_session()
    init_s = time.perf_counter() - t0
    vocab = sess.vocab_size()
    has_words = hasattr(sess, "mask_words")
    has_stats = hasattr(sess, "table_hits")

    all_ts = []
    steps_done = 0
    finished = False
    err = None
    cliff = 0  # steps >1ms — proxy for live compute_mask fallback
    table_hits = 0
    live_computes = 0
    miss_classes = {}  # quotient-class -> live-compute count
    has_class = hasattr(sess, "state_class")
    for _ in range(repeats):
        sess = open_session()
        ts = []
        try:
            step = 0
            while not sess.is_complete() and step < max_steps:
                t = time.perf_counter_ns()
                prev_live = sess.live_computes() if has_stats else 0
                if has_words:
                    # O(vocab/64) bitset copy + numpy unpack — same shape
                    # of work the xgrammar path does.
                    raw = np.frombuffer(
                        sess.mask_words(), dtype=np.uint8)
                    bits = np.unpackbits(raw, bitorder="little")
                    allowed = np.nonzero(bits)[0]
                else:
                    allowed = sess.allowed_ids()
                if has_stats and sess.live_computes() > prev_live and has_class:
                    cls = sess.state_class()
                    miss_classes[cls] = miss_classes.get(cls, 0) + 1
                if len(allowed) == 0:
                    break
                if policy == "greedy":
                    tid = int(pick_greedy(hf_tok, allowed))
                else:
                    tid = int(allowed[(step * 37 + 11) % len(allowed)])
                sess.feed_ids([tid])
                dt = (time.perf_counter_ns() - t) / 1e9
                ts.append(dt)
                if dt > 1e-3:
                    cliff += 1
                step += 1
            sess.finish()
            finished = True
        except Exception as e:  # noqa: BLE001 - report, don't hide
            err = f"{type(e).__name__}: {e}"
        if has_stats:
            table_hits += sess.table_hits()
            live_computes += sess.live_computes()
        all_ts.extend(ts)
        steps_done = max(steps_done, len(ts))
    out = {"init_s": init_s, "vocab": vocab,
           "mask_api": "mask_words" if has_words else "allowed_ids",
           "artifact": artifact, "policy": policy,
           "steps_completed": steps_done, "finish_ok": finished,
           "cliff_steps_over_1ms": cliff,
           "step_latency": summarize(all_ts), "error": err}
    fsm = getattr(sess, "fsm_states", None)
    out["fsm_states"] = fsm() if callable(fsm) else None
    if has_stats:
        out["table_hits"] = table_hits
        out["live_computes"] = live_computes
        out["table_hit_rate"] = (
            round(table_hits / (table_hits + live_computes), 4)
            if table_hits + live_computes else None)
        if miss_classes:
            out["miss_classes"] = miss_classes
    return out


def bench_xgrammar(schema_obj, tok_hf, hf_tok, vocab_size, max_steps,
                   repeats, policy="walk"):
    import numpy as np
    import xgrammar as xg

    t0 = time.perf_counter()
    ti = xg.TokenizerInfo.from_huggingface(tok_hf)
    ti_s = time.perf_counter() - t0

    t0 = time.perf_counter()
    grammar = xg.GrammarCompiler(ti).compile_json_schema(schema_obj)
    compile_s = time.perf_counter() - t0

    all_ts = []
    steps_done = 0
    finished = False
    err = None
    for _ in range(repeats):
        matcher = xg.GrammarMatcher(grammar)
        bitmask = xg.allocate_token_bitmask(1, ti.vocab_size)
        ts = []
        try:
            step = 0
            while not matcher.is_terminated() and step < max_steps:
                t = time.perf_counter_ns()
                matcher.fill_next_token_bitmask(bitmask)
                raw = bitmask.cpu().numpy().view(np.uint8)
                bits = np.unpackbits(raw, bitorder="little")
                allowed = np.nonzero(bits)[0]
                if len(allowed) == 0:
                    break
                if policy == "greedy":
                    tid = int(pick_greedy(hf_tok, allowed))
                else:
                    tid = int(allowed[(step * 37 + 11) % len(allowed)])
                if not matcher.accept_token(tid):
                    err = f"accept_token({tid}) rejected after bitmask allowed it"
                    break
                ts.append((time.perf_counter_ns() - t) / 1e9)
                step += 1
            finished = matcher.is_terminated()
        except Exception as e:  # noqa: BLE001
            err = f"{type(e).__name__}: {e}"
        all_ts.extend(ts)
        steps_done = max(steps_done, len(ts))
    return {"compile_s": compile_s, "tokenizer_info_s": ti_s,
            "vocab": vocab_size, "steps_completed": steps_done,
            "finish_ok": finished, "step_latency": summarize(all_ts),
            "error": err}


def bench_llguidance(schema_src, tok_hf, hf_tok, vocab_size, max_steps,
                     repeats, policy="walk"):
    import llguidance
    import llguidance.hf
    import numpy as np

    t0 = time.perf_counter()
    ll_tok = llguidance.hf.from_tokenizer(tok_hf)
    ti_s = time.perf_counter() - t0

    t0 = time.perf_counter()
    grm = llguidance.grammar_from("json_schema", schema_src)
    compile_s = time.perf_counter() - t0

    all_ts = []
    steps_done = 0
    finished = False
    err = None
    for _ in range(repeats):
        matcher = llguidance.LLMatcher(ll_tok, grm)
        ts = []
        try:
            step = 0
            while not matcher.is_stopped() and step < max_steps:
                t = time.perf_counter_ns()
                mask = matcher.compute_bitmask()
                bits = np.unpackbits(
                    np.frombuffer(mask, dtype=np.uint8), bitorder="little")
                allowed = np.nonzero(bits[:vocab_size])[0]
                if len(allowed) == 0:
                    break
                if policy == "greedy":
                    tid = int(pick_greedy(hf_tok, allowed))
                else:
                    tid = int(allowed[(step * 37 + 11) % len(allowed)])
                matcher.consume_token(tid)
                if matcher.is_error():
                    err = f"consume_token({tid}) errored after bitmask allowed it: {matcher.get_error()}"
                    break
                ts.append((time.perf_counter_ns() - t) / 1e9)
                step += 1
            finished = matcher.is_accepting() or matcher.is_stopped()
        except Exception as e:  # noqa: BLE001
            err = f"{type(e).__name__}: {e}"
        all_ts.extend(ts)
        steps_done = max(steps_done, len(ts))
    return {"compile_s": compile_s, "tokenizer_info_s": ti_s,
            "vocab": vocab_size, "steps_completed": steps_done,
            "finish_ok": finished, "step_latency": summarize(all_ts),
            "error": err}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--schema", required=True)
    ap.add_argument("--tokenizer", required=True)
    ap.add_argument("--max-steps", type=int, default=512)
    ap.add_argument("--repeats", type=int, default=5)
    ap.add_argument("--policy", choices=["walk", "greedy"], default="walk",
                    help="walk = adversarial pseudo-random (worst-case "
                         "coverage probe); greedy = closer-biased "
                         "completion (more realistic trajectory)")
    ap.add_argument("--artifact", default=None,
                    help="bench a compiled .air (with mask table) via "
                         "session_from_artifact instead of live compile")
    ap.add_argument("--out", default=None)
    args = ap.parse_args()

    schema_src = Path(args.schema).read_text()
    schema_obj = json.loads(schema_src)

    import agentir as agentir_mod
    from tokenizers import Tokenizer
    hf_tok = Tokenizer.from_file(args.tokenizer)

    result = {
        "benchmark": "mask_compare_greedy",
        "schema": str(args.schema),
        "tokenizer": str(args.tokenizer),
        "vocab_size": hf_tok.get_vocab_size(),
        # FSM-state count of the compiled schema+vocab — matrix dimension
        # (populated from the agentir artifact run below; null when the
        # session serves live-only with no enumerated mask table).
        "fsm_states": None,
        "max_steps": args.max_steps,
        "repeats": args.repeats,
        "env": env_manifest(agentir=agentir_mod),
        "agentir": bench_agentir(
            schema_src, args.tokenizer, hf_tok, args.max_steps,
            args.repeats, artifact=args.artifact, policy=args.policy),
    }
    result["fsm_states"] = result["agentir"].get("fsm_states")

    from transformers import PreTrainedTokenizerFast
    tok_hf = PreTrainedTokenizerFast(tokenizer_file=args.tokenizer)

    try:
        result["xgrammar"] = bench_xgrammar(
            schema_obj, tok_hf, hf_tok,
            result["agentir"]["vocab"], args.max_steps, args.repeats,
            policy=args.policy)
    except Exception as e:  # noqa: BLE001
        result["xgrammar"] = {"error": f"{type(e).__name__}: {e}"}

    try:
        result["llguidance"] = bench_llguidance(
            schema_src, tok_hf, hf_tok,
            result["agentir"]["vocab"], args.max_steps, args.repeats,
            policy=args.policy)
    except Exception as e:  # noqa: BLE001
        result["llguidance"] = {"error": f"{type(e).__name__}: {e}"}

    a = result["agentir"]["step_latency"]
    x = result.get("xgrammar", {}).get("step_latency", {})
    if a.get("mean_us") and x.get("mean_us"):
        result["agentir_mean_us"] = a["mean_us"]
        result["xgrammar_mean_us"] = x["mean_us"]
        result["ratio_agentir_over_xgrammar"] = round(
            a["mean_us"] / x["mean_us"], 2)
    lg = result.get("llguidance", {}).get("step_latency", {})
    if a.get("mean_us") and lg.get("mean_us"):
        result["llguidance_mean_us"] = lg["mean_us"]
        result["ratio_agentir_over_llguidance"] = round(
            a["mean_us"] / lg["mean_us"], 2)

    print(json.dumps(result, indent=2))
    if args.out:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out).write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
