#!/usr/bin/env bash
# Every published crate ships both license texts: Apache-2.0 requires its text to travel with
# the code. Also checks that llms.txt links only to files that exist. Run from the workspace root.
set -euo pipefail
status=0
for crate in axum-contract axum-contract-derive axum-contract-codegen; do
	files=$(cargo package -p "$crate" --list --allow-dirty --offline 2>/dev/null || cargo package -p "$crate" --list --allow-dirty)
	for want in LICENSE-MIT LICENSE-APACHE; do
		if ! grep -qx "$want" <<<"$files"; then
			echo "$crate: package is missing $want (symlink it from the workspace root)" >&2
			status=1
		fi
	done
done
# llms.txt links point at files on main: each linked path must exist.
for path in $(grep -oE 'raw.githubusercontent.com/paveg/axum-contract/main/[^)]+' llms.txt | sed 's|.*/main/||'); do
	if [ ! -e "$path" ]; then
		echo "llms.txt links to $path, which does not exist" >&2
		status=1
	fi
done
exit $status
