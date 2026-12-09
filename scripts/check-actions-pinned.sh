#!/usr/bin/env bash
# Every `uses:` must pin a full commit SHA and name its version: `@<40 hex> # vX.Y.Z`.
# Local actions (./...) are exempt.
set -euo pipefail
bad=$(grep -rnE '^\s*-?\s*uses:' .github \
  | grep -vE 'uses:\s*\./' \
  | grep -vE 'uses:\s*[^@[:space:]]+@[0-9a-f]{40}\s+#\s*\S' || true)
if [ -n "$bad" ]; then
  echo "Pin these actions as @<sha> # <version> (get the SHA with git ls-remote; peel tags with ^{}):"
  echo "$bad"
  exit 1
fi
