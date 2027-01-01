#!/usr/bin/env bash
# Hand tool of the integrator for the member-mutation check (#7692).
# NOT run by CI and NOT run by plain `cargo test` / `bazelisk test`.
#
# No per-card baseline list and no older-card shape suppression (--shapes / GX_MEMBER_OLD are
# disallowed): harmless findings are accepted only by an explicit CR-cited rule in HARMLESS,
# DEFAULTS, or same_meaning in crates/gx-compile/tests/member_check.rs.
#
#   tools/cards/member_check.sh --new          # default: cards not in census.ids; fails on findings or 0 checked
#   tools/cards/member_check.sh --ids <file>   # listed Oracle ids; fails on findings, missing/uncompilable ids, or 0 checked
#   tools/cards/member_check.sh --all          # all compiled cards; prints findings and summary
#
# Options:
#   --threads N          worker threads (default: nproc, capped at 8)
#   --release            build with --release instead of --profile fast
#   --skip-if-absent     exit 0 with SKIP when no oracle-grammar release is available
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"

MODE=new
IDS_FILE=""
THREADS=""
PROFILE_ARGS=(--profile fast)
SKIP_ABSENT=0

usage() {
	echo "usage: tools/cards/member_check.sh [--new|--ids FILE|--all] [--threads N] [--release] [--skip-if-absent]" >&2
	exit 2
}

while [ $# -gt 0 ]; do
	case $1 in
	--shapes)
		echo "member_check: --shapes is disallowed; accept shapes only by a CR-cited rule in HARMLESS, DEFAULTS, or same_meaning" >&2
		exit 2
		;;
	--new) MODE=new; shift ;;
	--all) MODE=all; shift ;;
	--ids) [ $# -ge 2 ] || usage; MODE=ids; IDS_FILE=$2; shift 2 ;;
	--threads) [ $# -ge 2 ] || usage; THREADS=$2; shift 2 ;;
	--release) PROFILE_ARGS=(--release); shift ;;
	--skip-if-absent) SKIP_ABSENT=1; shift ;;
	-h | --help) usage ;;
	*) usage ;;
	esac
done

if [ -n "${GX_MEMBER_OLD:-}" ]; then
	echo "member_check: GX_MEMBER_OLD is disallowed; accept shapes only by a CR-cited rule in HARMLESS, DEFAULTS, or same_meaning" >&2
	exit 2
fi

if [ -z "${GX_ORACLE_DIR:-}" ]; then
	if [ -e "$ROOT/.cards/oracle-grammar" ]; then
		GX_ORACLE_DIR=$(readlink -f "$ROOT/.cards/oracle-grammar")
		export GX_ORACLE_DIR
	elif [ "$SKIP_ABSENT" = 1 ]; then
		echo "member_check: SKIP: oracle-grammar release absent"
		exit 0
	else
		echo "member_check: GX_ORACLE_DIR is unset and .cards/oracle-grammar is missing" >&2
		exit 2
	fi
fi
export GX_ORACLE_REQUIRE=1

if [ -z "$THREADS" ]; then
	if command -v nproc >/dev/null 2>&1; then
		THREADS=$(nproc)
		[ "$THREADS" -gt 8 ] && THREADS=8
	else
		THREADS=8
	fi
fi
export GX_MEMBER_THREADS="$THREADS"

CENSUS="$ROOT/crates/gx-compile/tests/census.ids"

case "$MODE" in
new)
	[ -f "$CENSUS" ] || { echo "member_check: census file not found: $CENSUS" >&2; exit 2; }
	export GX_MEMBER_IDS=all
	export GX_MEMBER_SKIP="$CENSUS"
	export GX_MEMBER_FAIL=1
	;;
all)
	export GX_MEMBER_IDS=all
	;;
ids)
	[ -f "$IDS_FILE" ] || { echo "member_check: ids file not found: $IDS_FILE" >&2; exit 2; }
	unset GX_MEMBER_SKIP
	export GX_MEMBER_IDS
	GX_MEMBER_IDS=$(realpath "$IDS_FILE")
	export GX_MEMBER_FAIL=1
	;;
esac

set +e
cargo test "${PROFILE_ARGS[@]}" -p gx-compile --test tests member_check::member_check -- --exact --nocapture \
	| awk '
		{ print; fflush() }
		/^test result: .* [1-9][0-9]* passed;/ { ran = 1 }
		/^test result: .* [1-9][0-9]* failed;/ { ran = 1 }
		END { if (!ran) exit 42 }
	'
status=("${PIPESTATUS[@]}")
rc_cargo=${status[0]}
rc_awk=${status[1]}
set -e

if [ "$rc_cargo" -ne 0 ]; then
	exit "$rc_cargo"
fi
if [ "$rc_awk" -ne 0 ]; then
	echo "member_check: no test ran (did member_check::member_check get renamed?)" >&2
	exit 1
fi
