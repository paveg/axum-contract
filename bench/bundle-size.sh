#!/usr/bin/env bash
# Minified + gzipped size of the TypeScript files codegen writes for the test fixture (12 routes),
# bundled by esbuild. "own" leaves zod and valibot out; "with library" bundles what the file uses.
# Needs `npm ci` in crates/axum-contract-codegen/tests/ts first (zod, valibot). Results: docs/performance.md.
set -euo pipefail
cd "$(dirname "$0")/../crates/axum-contract-codegen/tests/ts"
esbuild="npx --yes esbuild@0.28.2"

size() { # $1 = label, $2 = module source, $3 = extra esbuild flags
  local bytes
  bytes=$(printf '%s' "$2" | $esbuild --bundle --minify --format=esm --log-level=error \
    --loader=ts --sourcefile=entry.ts ${3:-} | gzip -9 | wc -c)
  printf '%-28s %6.1f KB\n' "$1" "$(echo "$bytes / 1024" | bc -l)"
}

size "client.ts" 'export { createClient } from "./generated/client.ts";'
size "zod.ts (own)" 'export * from "./generated/zod.ts";' "--external:zod"
size "zod.ts (with zod)" 'export * from "./generated/zod.ts";'
size "valibot.ts (own)" 'export * from "./generated/valibot.ts";' "--external:valibot"
size "valibot.ts (with valibot)" 'export * from "./generated/valibot.ts";'
