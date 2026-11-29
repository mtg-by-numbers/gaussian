#!/usr/bin/env bash
# No `alloc` (and no `std`) in any file of the core crates' src/, not only lib.rs:
# `extern crate alloc` builds fine for a no-std target, so only a scan finds it.
# A tools/gate.sh step (`no-alloc`, hard). Design: docs/hld/14-speed-alloc.md,
# "Invariants and verify".
#
#   tools/static/no_alloc.sh [SRC_DIR...]    # default: the core crates' src/
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
[ $# -gt 0 ] || set -- crates/gx-state/src crates/gx-prog/src crates/gx-view/src crates/gx-core/src
# `core::alloc::Layout` is core, not alloc: a path segment after `::` is skipped.
pattern='extern[[:space:]]+crate[[:space:]]+(alloc|std)\b|(^|[^A-Za-z0-9_:])(alloc|std)::'
hits=$(grep -rnE --include='*.rs' "$pattern" "$@")
if [ -n "$hits" ]; then
	echo "$hits"
	echo "no-alloc: core sources name alloc or std (above)"
	exit 1
fi
n=$(find "$@" -name '*.rs' | wc -l)
echo "no-alloc: $n core source files, none names alloc or std [tier: hard]"
