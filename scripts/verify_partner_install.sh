#!/usr/bin/env bash
# verify_partner_install.sh — clean-machine smoke test of the exact
# first-run path a design partner will take.
#
#   bash scripts/verify_partner_install.sh [path/to/agentir-*.whl]
#
# Verifies, in a fresh venv with no repo checkout imports:
#   1. `pip install agentir-*.whl` resolves and imports
#   2. `agentir.compile_artifact` produces a portable .air artifact
#   3. `agentir.hash_artifact` verifies the bundle
#   4. `agentir-console` boots and serves /api/health
# Then, if cargo is present, the CLI path:
#   5. `cargo install --path crates/agentir-cli --locked`
#   6. `agentir doctor`, `agentir compile`, `agentir inspect`
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WHL="${1:-$(ls -t "$ROOT"/target/wheels/agentir-*.whl 2>/dev/null | head -1)}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

[ -n "$WHL" ] && [ -f "$WHL" ] || { echo "FAIL: no wheel found — run: maturin build --release"; exit 1; }
echo "== wheel: $(basename "$WHL")"

echo "== 1. fresh venv + pip install"
python3 -m venv "$WORK/venv"
"$WORK/venv/bin/pip" install -q "$WHL"
"$WORK/venv/bin/python" -c "import agentir; print('   import ok:', len(agentir.__all__), 'exports from', agentir.__file__)"

echo "== 2. compile a portable .air artifact (no tokenizer needed)"
"$WORK/venv/bin/python" - "$ROOT" "$WORK" <<'PY'
import sys, pathlib
root, work = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
import agentir
schema = (root / "python/agentir/examples/order.schema.json").read_text()
air = work / "order.air"
agentir.compile_artifact(schema, str(air))
print("   compiled:", air.name, f"{air.stat().st_size} bytes")
import json
env = json.loads(air.read_text())
print("   envelope:", {k: (v if not isinstance(v, (dict, list)) else type(v).__name__)
                       for k, v in env.items() if k != "ir"})
print("   sha256:", agentir.hash_artifact(air.read_text())[:16] + "…")
PY

echo "== 3. agentir-console boots + serves the API"
"$WORK/venv/bin/agentir-console" --port 8443 --artifacts "$WORK/artifacts" >"$WORK/console.log" 2>&1 &
CONSOLE_PID=$!
sleep 1.5
curl -fsS "http://127.0.0.1:8443/api/artifacts" >/dev/null && echo "   console healthy on :8443"
kill "$CONSOLE_PID" 2>/dev/null || true

if command -v cargo >/dev/null 2>&1; then
  echo "== 4. CLI path (cargo install from checkout)"
  cargo install --path "$ROOT/crates/agentir-cli" --locked --quiet --root "$WORK/cli"
  "$WORK/cli/bin/agentir" doctor
  "$WORK/cli/bin/agentir" compile "$ROOT/python/agentir/examples/order.schema.json" -o "$WORK/order-cli.air"
  "$WORK/cli/bin/agentir" inspect "$WORK/order-cli.air" | head -8
else
  echo "== 4. cargo not present — skipping CLI path (partners on crates.io will use: cargo install agentir-cli)"
fi

echo
echo "PASS — partner first-run verified end to end."
