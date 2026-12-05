#!/usr/bin/env bash
# The hard static checks, one per tools/gate.sh step. Each prints one summary
# line with its tier; tools/static/fixtures.sh proves each can fail.
#
#   tools/static/check.sh no-std   [MANIFEST]  # core crates build for x86_64-unknown-none (no std there)
#   tools/static/check.sh doctests [MANIFEST]  # cargo test --doc, every crate
#   tools/static/check.sh deny     [MANIFEST]  # deny.toml: licences, crates.io only, crate allowlist
#   tools/static/check.sh shell    [FILE...]   # shellcheck tools/**/*.sh, ops/runner/*.sh and crates/*/lint/*.sh
#
# With no MANIFEST the check covers the workspace. Design: docs/hld/14-speed-alloc.md,
# "Invariants and verify".
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1

NOSTD_TARGET=x86_64-unknown-none
CORE=(gx-state gx-prog gx-view gx-core)

no_std() {
	local args=()
	if [ $# -gt 0 ]; then
		args=(--manifest-path "$1" --target-dir target/static-fixtures)
	else
		for c in "${CORE[@]}"; do args+=(-p "$c"); done
		args+=(--target-dir target/static)
	fi
	# Debug assertions off: the engine break switch (gx-state mutant.rs) names std only
	# under cfg(debug_assertions), so this proves production core code needs no std.
	CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false cargo build --quiet --lib --target "$NOSTD_TARGET" "${args[@]}" || return 1
	echo "no-std: ${*:-${CORE[*]}} build for $NOSTD_TARGET [tier: hard]"
}

doctests() {
	local args=(--workspace)
	[ $# -gt 0 ] && args=(--manifest-path "$1" --target-dir target/static-fixtures)
	local out rc
	out=$(cargo test --quiet --doc "${args[@]}" 2>&1)
	rc=$?
	if [ "$rc" -ne 0 ]; then
		echo "$out" | tail -30
		return 1
	fi
	echo "doctests: $(grep -E '^test result' <<<"$out" | awk '{s += $4} END {print s + 0}') passed [tier: hard]"
}

deny() {
	local args=()
	[ $# -gt 0 ] && args=(--manifest-path "$1")
	cargo deny --log-level error --config "$PWD/deny.toml" "${args[@]}" check bans licenses sources || return 1
	echo "deny: bans, licenses, sources ok against deny.toml [tier: hard]"
}

shell() {
	local files=("$@")
	if [ ${#files[@]} -eq 0 ]; then
		mapfile -t files < <(find tools -path tools/static/fixtures -prune -o -name '*.sh' -print | sort)
		files+=(ops/runner/*.sh crates/*/lint/*.sh)
	fi
	.bin/shellcheck "${files[@]}" || return 1
	echo "shell: ${#files[@]} scripts pass shellcheck $(.bin/shellcheck --version | sed -n 's/^version: //p') [tier: hard]"
}

cmd=${1:-}
shift || true
case "$cmd" in
no-std) no_std "$@" ;;
doctests) doctests "$@" ;;
deny) deny "$@" ;;
shell) shell "$@" ;;
*)
	echo "usage: tools/static/check.sh no-std|doctests|deny|shell [ARGS]"
	exit 2
	;;
esac
