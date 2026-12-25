#!/usr/bin/env python3
"""AgentIR quickstart: schema -> .air artifact -> per-token mask session.

Requires: `pip install agentir` (or a locally built wheel) and a
HuggingFace `tokenizer.json` for the model you intend to serve.

Usage:
    python examples/quickstart.py order.schema.json tokenizer.json
"""

import sys
from pathlib import Path

import agentir


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2

    schema_path, tokenizer_path = sys.argv[1], sys.argv[2]
    schema_json = Path(schema_path).read_text()

    # 1. Compile: schema -> IR -> decode session bound to the tokenizer.
    session = agentir.compile(schema_json, tokenizer_path)
    print(f"compiled: vocab_size={session.vocab_size()}")

    # 2. Inspect the start-state mask: bit i set = token i allowed.
    mask = session.bitmask()
    ones = sum(b.bit_count() for b in mask)
    print(f"start state: {ones} / {session.vocab_size()} tokens allowed")

    # 3. Feed decode steps. In a real run these ids come from the sampler;
    #    here we feed the first allowed id to prove the FSM advances.
    steps = 0
    while steps < 8 and not session.is_complete():
        ids = session.allowed_ids()
        if not ids:
            break
        session.feed_ids(ids[:1])
        steps += 1
        print(f"step {steps}: fed id={ids[0]}, still valid")

    try:
        session.finish()
        print("finish: output complete and schema-valid")
    except agentir.IncompleteOutputError as e:
        print(f"finish: incomplete — {e}")

    # 4. Round-trip through the portable .air artifact format.
    agentir.compile_artifact(schema_json, "order.air")
    print("artifact: wrote order.air")
    session2 = agentir.session_from_artifact("order.air", tokenizer_path)
    print(f"reloaded: vocab_size={session2.vocab_size()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
