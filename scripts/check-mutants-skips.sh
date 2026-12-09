#!/usr/bin/env bash
# Mutants may be skipped only one at a time, for equivalent mutants: `#[mutants::skip]` with
# `// mutants: equivalent, <why>` on the line above. Exclusions by config or by CLI flag, which
# carry no per-mutant reason, are refused.
set -euo pipefail
status=0
while IFS=: read -r file line _; do
  prev=$(sed -n "$((line - 1))p" "$file")
  if ! grep -qE '^\s*//\s*mutants:\s*equivalent,\s*\S' <<<"$prev"; then
    echo "$file:$line: put '// mutants: equivalent, <reason>' on the line above #[mutants::skip]"
    status=1
  fi
done < <(grep -rnE 'mutants\s*::\s*skip' crates || true)
if grep -nE '^\s*(exclude|examine)_(re|globs)\s*=' .cargo/mutants.toml; then
  echo ".cargo/mutants.toml: exclude/examine filters hide mutants; use #[mutants::skip] with a reason"
  status=1
fi
if grep -nE 'cargo mutants.*(\s(-e|-E|-f|-F)\s|--(exclude|exclude-re|examine-re|file|re)[=[:space:]])' .github/workflows/*.yml; then
  echo ".github/workflows: cargo mutants filter flags hide mutants; use #[mutants::skip] with a reason"
  status=1
fi
exit $status
