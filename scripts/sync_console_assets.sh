#!/usr/bin/env bash
# Sync console static assets into python/agentir/ so the packaged wheel
# serves the same console as the repo checkout. Run after editing ui/,
# site/assets/{tokens.css,logo-mark.svg}, or examples/.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

rsync -a --delete --exclude '__pycache__' "$ROOT/ui/" "$ROOT/python/agentir/ui/"
mkdir -p "$ROOT/python/agentir/site/assets" "$ROOT/python/agentir/examples"
rsync -a "$ROOT/site/assets/tokens.css" "$ROOT/site/assets/logo-mark.svg" \
  "$ROOT/python/agentir/site/assets/"
rsync -a --delete --exclude '__pycache__' \
  "$ROOT/examples/" "$ROOT/python/agentir/examples/"
cp "$ROOT/CHANGELOG.md" "$ROOT/python/agentir/CHANGELOG.md"
echo "console assets synced into python/agentir/"
