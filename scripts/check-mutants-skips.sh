#!/usr/bin/env bash
# `#[mutants::skip]` is only for equivalent mutants and needs its reason in a comment on the line
# above, e.g. `// mutants: equivalent, <why>`.
set -euo pipefail
status=0
while IFS=: read -r file line _; do
  prev=$(sed -n "$((line - 1))p" "$file")
  if ! grep -qE '^\s*//\s*mutants:\s*equivalent,\s*\S' <<<"$prev"; then
    echo "$file:$line: put '// mutants: equivalent, <reason>' on the line above #[mutants::skip]"
    status=1
  fi
done < <(grep -rnE '#\[mutants::skip\]' crates || true)
exit $status
