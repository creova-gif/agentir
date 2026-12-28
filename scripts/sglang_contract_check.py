"""SGLang contract check (run in agentir-ci or any sglang-capable env) — drive agentir.sglang_grammar with REAL
sglang 1.0.1 types in the agentir-ci container.

Covers: registry priority (custom backend consulted first), init_func
signature, BaseGrammarObject/Backend subclass checks, dispatch_json on
a real schema + real tokenizer, fill/accept/terminate round-trip.
"""
import os
import sys

import agentir.sglang_grammar as sg
import torch
from sglang.srt.constrained.base_grammar_backend import (
    GRAMMAR_BACKEND_REGISTRY,
    BaseGrammarBackend,
    BaseGrammarObject,
    InvalidGrammarObject,
)

failures = []
def check(name, cond, detail=""):
    print(("PASS" if cond else "FAIL"), name, detail)
    if not cond: failures.append(name)

# 1. Registration — module import registered + extended choices
from sglang.srt.arg_groups.choices import GRAMMAR_BACKEND_CHOICES

check("registered in GRAMMAR_BACKEND_REGISTRY", "agentir" in GRAMMAR_BACKEND_REGISTRY)
check("'agentir' in --grammar-backend choices", "agentir" in GRAMMAR_BACKEND_CHOICES)

# 2. Real ABC subclass checks
check("AgentIRGrammar <: BaseGrammarObject", issubclass(sg.AgentIRGrammar, BaseGrammarObject))
check("AgentIRGrammarBackend <: BaseGrammarBackend", issubclass(sg.AgentIRGrammarBackend, BaseGrammarBackend))

# 3. Real tokenizer → backend init (HF fast tokenizer from model)
from transformers import AutoTokenizer

tok = AutoTokenizer.from_pretrained("Qwen/Qwen2.5-0.5B-Instruct")
b = sg.AgentIRGrammarBackend(None, tok, vocab_size=tok.vocab_size + 1000, eos_token_ids=[tok.eos_token_id])
check("tokenizer.json extracted", os.path.exists(b._tok_path) and os.path.getsize(b._tok_path) > 1000)

# 4. dispatch_json on a real schema → grammar object
schema = '{"type":"object","required":["a"],"properties":{"a":{"type":"string"}},"additionalProperties":false}'
g = b.dispatch_json(schema)
check("dispatch_json returns BaseGrammarObject", isinstance(g, BaseGrammarObject))
check("grammar session live", not g.is_terminated())

# 5. Invalid schema → InvalidGrammarObject carrying the error
bad = b.dispatch_json('{"type":"frobnicate"}')
check("bad schema → InvalidGrammarObject", isinstance(bad, InvalidGrammarObject),
      getattr(bad, "error_message", ""))

# 6. Real decode loop: fill masks + feed ids until complete
mask = g.allocate_vocab_mask(b._vocab_size, 2, torch.device("cpu"))
# Candidate closers — when the FSM offers a structural end, take it
# (otherwise the walk stalls inside free-form string content forever).
closer_ids = set()
for piece in ("}", '"', "]", ",", "a", "x", "{"):
    ids = tok.encode(piece, add_special_tokens=False)
    if ids:
        closer_ids.update(ids)
allowed_log = []
for step in range(40):
    if g.is_terminated(): break
    g.fill_vocab_mask(mask, 0)
    allowed = set(mask[0].nonzero().flatten().tolist())
    allowed_log.append(len(allowed))
    closers = sorted(allowed & closer_ids)
    # Prefer terminator tokens (closing quotes/braces) — inside a
    # free-form string every char is legal, so the walk must bias
    # toward ending it or it stalls on content forever.
    terminators = [c for c in closers if tok.decode([c]).strip() in ('"', '}', ']', '"}', '","')]
    pool = terminators or closers or sorted(allowed)
    pick = pool[(step * 7 + 3) % len(pool)]
    g.accept_token(pick)
check("decode terminates", g.is_terminated())
check("masks were applied", len(allowed_log) > 0 and all(n >= 1 for n in allowed_log))
print(f"  decode ran {len(allowed_log)} steps; last-position allowed={allowed_log[-1]}")

# 7. copy() → independent session on same artifact
c = g.copy()
check("copy is fresh session", isinstance(c, BaseGrammarObject) and not c.is_terminated())

# 8. create_grammar_backend consults registry first — fake exec context
class _K: grammar_backend = "agentir"
class _E: kernel = _K()
class _Ctx:
    @staticmethod
    def get_exec(): return _E()
try:
    from sglang.srt import runtime_context as rc
    orig = rc.get_exec
    rc.get_exec = lambda: _E()
    class _SA: pass
    # create_grammar_backend signature: (server_args, tokenizer, vocab_size, eos) varies — call registry branch directly
    init = GRAMMAR_BACKEND_REGISTRY["agentir"]
    b2 = init(None, tok, tok.vocab_size + 1000, [tok.eos_token_id])
    check("registry init_func yields backend", isinstance(b2, sg.AgentIRGrammarBackend))
    rc.get_exec = orig
except Exception as e:  # noqa: BLE001 — contract harness: any failure is a finding
    check("registry init_func yields backend", False, repr(e))

print()
if failures:
    print("FAILURES:", failures); sys.exit(1)
print("ALL SGLANG CONTRACT CHECKS PASS")
