#!/usr/bin/env bash
# build_wheel_index.sh — generate a PEP 503 "simple" package index that
# points `pip install agentir` at our GitHub Release wheels.
#
# Why this exists: `agentir` on pypi.org is name-squatted (0.0.0.dev0
# placeholder). While the PEP 541 reclamation runs, this static index
# gives us a real `pip install agentir` path in days, not weeks:
#
#   pip install agentir --index-url https://creova-gif.github.io/agentir/simple/
#
# Usage (run after the release workflow uploads assets to the tag):
#   bash scripts/build_wheel_index.sh v0.1.0 [outdir]
#
# Produces outdir/simple/{index.html, agentir/index.html}, which you
# publish via GitHub Pages (branch gh-pages or /docs).
set -euo pipefail

TAG="${1:?usage: build_wheel_index.sh <tag> [outdir]}"
OUT="${2:-wheel-index}"
REPO="creova-gif/agentir"
DL="https://github.com/$REPO/releases/download/$TAG"

command -v gh >/dev/null || { echo "needs gh CLI"; exit 1; }

mkdir -p "$OUT/simple/agentir"

# Release asset names + sha256 (from the release itself when present,
# else recompute against downloaded files). bash-3.2-safe: no mapfile.
ASSETS=()
while IFS= read -r f; do ASSETS+=("$f"); done < <(gh release view "$TAG" --repo "$REPO" \
  --json assets -q '.assets[].name' | grep -E '\.(whl|tar\.gz)$' || true)
[ "${#ASSETS[@]}" -gt 0 ] || { echo "no wheels/sdist on $TAG yet — run the release first"; exit 1; }

{
  echo '<!DOCTYPE html><html><head><title>Simple index</title></head><body>'
  echo '<a href="agentir/">agentir</a><br>'
  echo '</body></html>'
} > "$OUT/simple/index.html"

{
  echo '<!DOCTYPE html><html><head><title>Links for agentir</title>'
  echo '<meta name="pypi:repository-version" content="1.0"></head><body>'
  echo '<h1>Links for agentir</h1>'
  for f in "${ASSETS[@]}"; do
    url="$DL/$f"
    sha=$(gh release view "$TAG" --repo "$REPO" --json assets \
          -q ".assets[] | select(.name==\"$f\") | .digest" 2>/dev/null | sed 's/sha256://')
    [ -n "$sha" ] && frag="#sha256=$sha" || frag=""
    echo "<a href=\"$url$frag\">$f</a><br>"
  done
  echo '</body></html>'
} > "$OUT/simple/agentir/index.html"

echo "index written to $OUT/simple/ — publish it, then:"
echo "  pip install agentir --index-url https://creova-gif.github.io/agentir/simple/"
