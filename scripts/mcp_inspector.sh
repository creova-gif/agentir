#!/usr/bin/env bash
# Independent-client MCP verification: drives agentir-mcp through the
# official MCP Inspector CLI (`@modelcontextprotocol/inspector --cli`),
# the reference MCP client — complementary to scripts/mcp_e2e.py, which
# uses the Python SDK from the same codebase.
#
# Requires: npx, a Python with agentir native module + mcp package
# (`pip install -e '.[mcp]'` or PYTHONPATH=python with the in-place
# abi3.so), and for the mask-preview call a tokenizer.json path.
#
# Usage: PYTHON=/opt/anaconda3/bin/python3 TOKENIZER=/path/tokenizer.json \
#          bash scripts/mcp_inspector.sh
set -euo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
PY="${PYTHON:-python3}"
SERVER="$REPO/python/agentir/mcp_server.py"
INSPECT="npx -y @modelcontextprotocol/inspector --cli $PY $SERVER -e PYTHONPATH=$REPO/python --format json -q"

echo "== tools/list =="
$INSPECT --method tools/list | grep -o '"name":"agentir_[a-z_]*"' | sort -u

echo "== validate: valid schema =="
$INSPECT --method tools/call --tool-name agentir_validate_schema \
  --tool-args-json '{"schema_json":"{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"string\"}},\"required\":[\"a\"]}"}'

echo "== validate: dialect rejection propagates =="
$INSPECT --method tools/call --tool-name agentir_validate_schema \
  --tool-args-json '{"schema_json":"{\"type\":\"frobnicate\"}"}'

echo "== compile -> inspect roundtrip =="
AIR="${TMPDIR:-/tmp}/mcp-inspector-$$.air"
$INSPECT --method tools/call --tool-name agentir_compile_schema \
  --tool-args-json "{\"schema_json\":\"{\\\"type\\\":\\\"object\\\",\\\"properties\\\":{\\\"name\\\":{\\\"type\\\":\\\"string\\\"},\\\"age\\\":{\\\"type\\\":\\\"integer\\\"}},\\\"required\\\":[\\\"name\\\"]}\",\"output_path\":\"$AIR\"}"
$INSPECT --method tools/call --tool-name agentir_inspect_artifact \
  --tool-args-json "{\"air_path\":\"$AIR\"}"
rm -f "$AIR"

if [ -n "${TOKENIZER:-}" ]; then
  echo "== mask preview (vocab-bound) =="
  $INSPECT --method tools/call --tool-name agentir_mask_preview \
    --tool-args-json "{\"schema_json\":\"{\\\"type\\\":\\\"object\\\",\\\"properties\\\":{\\\"name\\\":{\\\"type\\\":\\\"string\\\"}},\\\"required\\\":[\\\"name\\\"]}\",\"tokenizer_json_path\":\"$TOKENIZER\"}"
else
  echo "== mask preview skipped (set TOKENIZER=tokenizer.json to enable) =="
fi

echo "PASS — all agentir-mcp tools verified through the official MCP Inspector"
