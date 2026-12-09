#!/usr/bin/env bash
# Every `uses:` must pin a full commit SHA and name its version: `@<40 hex> # vX.Y.Z`.
# Local actions (./...) are exempt. Block, flow (`{uses: ...}`) and quoted-key styles are all read.
set -euo pipefail
key='["'"'"']?uses["'"'"']?[[:space:]]*:'
status=0
while IFS=: read -r file line text; do
  while read -r value; do
    value=${value#*:}
    value=$(sed -E "s/^[[:space:]]*[\"']?//; s/[\"']?$//" <<<"$value")
    [[ $value == ./* ]] && continue
    if ! [[ $value =~ ^[^@[:space:]]+@[0-9a-f]{40}$ ]] || ! grep -qE "#[[:space:]]*\S" <<<"${text#*"$value"}"; then
      echo "$file:$line: pin as @<sha> # <version> (git ls-remote; peel tags with ^{}): $text"
      status=1
    fi
  done < <(grep -oE "$key[[:space:]]*[^,}[:space:]]*" <<<"$text")
done < <(grep -rnE "$key" .github || true)
exit $status
