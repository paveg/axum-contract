#!/usr/bin/env bash
# Builds the demo page into demo/_site: index.html plus the wasm-pack output in pkg/.
# Extra arguments go to wasm-pack build (e.g. --no-opt to skip wasm-opt).
set -euo pipefail
cd "$(dirname "$0")"
wasm-pack build --target web --release --no-typescript --no-pack --out-dir pkg "$@"
rm -rf _site
mkdir -p _site/pkg
cp index.html _site/
cp pkg/axum_contract_demo.js pkg/axum_contract_demo_bg.wasm _site/pkg/
