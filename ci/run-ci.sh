#!/usr/bin/env bash
# Run the ci.yml jobs locally inside the agentir-ci container.
# Usage (in container, repo mounted at /src): bash ci/run-ci.sh [test|bench|mcp|all]
set -uo pipefail

# Mirror actions/checkout: work on a clean clone of /src HEAD, not the
# mounted worktree (which may carry untracked artifacts like *.abi3.so).
# CI_CLEAN=0 opts out to test uncommitted changes.
if [ "${CI_CLEAN:-1}" = "1" ]; then
  git clone --quiet /src /work && cd /work
fi

job_test() {
  cargo fmt --check \
    && cargo clippy --workspace -- -D warnings \
    && cargo test --workspace \
    && cargo audit \
    && gitleaks detect --source . --verbose
}

job_bench() {
  cargo build --release -p agentir-cli || return 1
  AGENTIR="${CARGO_TARGET_DIR:-target}/release/agentir"

  curl -sL --fail \
    https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct/resolve/main/tokenizer.json \
    -o /tmp/qwen-tokenizer.json || return 1
  echo "c0382117ea329cdf097041132f6d735924b697924d6f6fc3945713e96ce87539  /tmp/qwen-tokenizer.json" \
    | sha256sum -c - || return 1

  for f in benchmarks/workflows/*.awir benchmarks/workflows/traces/*.awir; do
    "$AGENTIR" awir validate "$f" || return 1
  done

  T=/tmp/qwen-tokenizer.json
  "$AGENTIR" awir run benchmarks/workflows/invoice-audit.awir --tokenizer $T --replay benchmarks/workflows/replays/invoice-audit.json || return 1
  "$AGENTIR" awir run benchmarks/workflows/order-lookup.awir --tokenizer $T --replay benchmarks/workflows/replays/order-lookup.json || return 1
  "$AGENTIR" awir run benchmarks/workflows/kv-handoff.awir --tokenizer $T --replay benchmarks/workflows/replays/kv-handoff.json || return 1

  for t in qwen-greedy qwen-adversarial qwen-strict qwen35-ollama-jsonschema; do
    "$AGENTIR" awir run benchmarks/workflows/traces/person-card.awir \
      --tokenizer $T --replay benchmarks/workflows/traces/$t.txt || return 1
  done
  "$AGENTIR" awir run benchmarks/workflows/metricgate-interpret.awir \
    --tokenizer $T --replay benchmarks/workflows/traces/metricgate-qwen35-metricquery.txt || return 1
  "$AGENTIR" awir run benchmarks/workflows/keelway-policy.awir \
    --tokenizer $T --replay benchmarks/workflows/traces/keelway-policy-qwen35-evidencepolicy.txt || return 1
}

job_mcp() {
  maturin build --release -o dist \
    && pip install --force-reinstall dist/agentir*.whl \
    && python3 scripts/mcp_e2e.py
}

run() {
  echo "=== job: $1 ==="
  if "job_$1"; then echo "=== $1: PASS ==="; else echo "=== $1: FAIL ==="; return 1; fi
}

status=0
jobs="${*:-all}"
[ "$jobs" = "all" ] && jobs="test bench mcp"
for j in $jobs; do
  case "$j" in
    test|bench|mcp) run "$j" || status=1 ;;
    *) echo "usage: $0 [test|bench|mcp|all]" >&2; exit 2 ;;
  esac
done
exit $status
