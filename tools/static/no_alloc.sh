#!/usr/bin/env bash
# No `alloc` (and no `std`) in any file of the core crates' src/, not only lib.rs:
# `extern crate alloc` builds fine for a no-std target, so only a scan finds it.
# A tools/gate.sh step (`no-alloc`, hard). Design: docs/hld/14-speed-alloc.md,
# "Invariants and verify".
#
#   tools/static/no_alloc.sh [SRC_DIR...]    # default: the core crates' src/
#
# The default scan exempts exactly one file, the test-only engine break switch
# (owner decision D-MUT1): it names std only under cfg(debug_assertions), and the
# `no-std` step builds with debug assertions off. Explicit SRC_DIR args exempt nothing.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
exempt=
note=
if [ $# -eq 0 ]; then
	set -- crates/gx-state/src crates/gx-prog/src crates/gx-view/src crates/gx-core/src
	exempt=crates/gx-state/src/mutant.rs
	note="; exempt: $exempt (debug-only switch)"
fi
# `core::alloc::Layout` is core, not alloc: a path segment after `::` is skipped.
pattern='extern[[:space:]]+crate[[:space:]]+(alloc|std)\b|(^|[^A-Za-z0-9_:])(alloc|std)::'
hits=$(grep -rnE --include='*.rs' "$pattern" "$@")
[ -z "$exempt" ] || hits=$(grep -v "^$exempt:" <<<"$hits")
if [ -n "$hits" ]; then
	echo "$hits"
	echo "no-alloc: core sources name alloc or std (above)"
	exit 1
fi
n=$(find "$@" -name '*.rs' | wc -l)
echo "no-alloc: $n core source files, none names alloc or std$note [tier: hard]"
