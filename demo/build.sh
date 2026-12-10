#!/usr/bin/env bash
# Builds the demo page into demo/_site: index.html, handler.rs and the wasm-pack output in pkg/.
# Extra arguments go to wasm-pack build (e.g. --no-opt to skip wasm-opt).
set -euo pipefail
cd "$(dirname "$0")"
wasm-pack build --target web --release --no-typescript --no-pack --out-dir pkg "$@"
rm -rf _site
mkdir -p _site/pkg
cp index.html _site/
# The page shows the route's source, read from src/lib.rs so it never drifts.
awk '/demo:end/{f=0} f; /demo:start/{f=1}' src/lib.rs > _site/handler.rs
cp pkg/axum_contract_demo.js pkg/axum_contract_demo_bg.wasm _site/pkg/
