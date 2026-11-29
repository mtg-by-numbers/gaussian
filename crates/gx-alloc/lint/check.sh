#!/usr/bin/env bash
# Proves the workspace clippy.toml holds: clippy must reject the HashMap in the
# core-crate fixture with disallowed_types. A tools/gate.sh step.
# Design: docs/hld/14-speed-alloc.md, "Invariants and verify"; story #121.
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 1
out=$(cargo clippy --quiet --manifest-path crates/gx-alloc/lint/core-hashmap/Cargo.toml \
	--target-dir target/lint-fixture -- -D warnings 2>&1)
rc=$?
if [ "$rc" -eq 0 ]; then
	echo "lint fixture: clippy accepted a HashMap in a core crate; clippy.toml's disallowed-types does not hold"
	exit 1
fi
for want in "disallowed_types" "std::collections::HashMap"; do
	if ! grep -qF "$want" <<<"$out"; then
		echo "lint fixture: clippy failed, but not on '$want':"
		echo "$out" | tail -20
		exit 1
	fi
done
echo "lint fixture: clippy rejects a HashMap in a core crate (disallowed_types)"
