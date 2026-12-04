#!/usr/bin/env bash
# Build a profile-guided-optimisation (PGO) `gx-bench` from a fixed training set
# (docs/bench/profiling.md "Profile-guided optimisation").
#
#   tools/bench/pgo.sh [--dry-run]   # instrumented build, train, merge, optimised build; prints the binary
#   tools/bench/pgo.sh --measure     # report-only: Callgrind Ir of the measure corpus, release against PGO
#   tools/bench/pgo.sh --help
#
# The release profile is fat LTO with one codegen unit; this adds the other half of
# the story, the branch and call frequencies of real games. All of it lands under
# target/ and is never committed (a stale profile silently loses the gain):
#
#   target/pgo-gen/   the `-Cprofile-generate` build and the raw `.profraw` profiles
#   target/pgo/       the `-Cprofile-use` build; its binary is `target/pgo/release/gx-bench`
#
# The training set is fixed seeds and Oracle ids only (no card names, no list
# files): `real_cmdr_whole`, whole four-seat Commander games on the pinned id
# decks, the seeded games of `--random-game`, and every gated row of
# tools/bench/regress.py at its `tools/bench/run.py` COUNTS low count. Training is
# seeds 1..300; the measure corpus is seeds 5001..5400, disjoint, so a measured
# game is never one the profile was trained on.
#
# This is a throughput build, not the gate: the gate's Callgrind `Ir` rows must not
# depend on a profile (a profile moves with every code change), so nothing here
# writes a baseline or a gated row.
#
#   GX_PGO_TRAIN_GAMES   games in each training part (seeds 1..N) [300]
#   GX_PGO_MEASURE_GAMES games in the measure corpus (seeds 5001..) [400]
#   GX_PGO_GEN_DIR, GX_PGO_OUT_DIR   build directories [target/pgo-gen, target/pgo]
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
GEN_DIR=${GX_PGO_GEN_DIR:-$ROOT/target/pgo-gen}
OUT_DIR=${GX_PGO_OUT_DIR:-$ROOT/target/pgo}
PROF_DIR=$GEN_DIR/profraw
PROFDATA=$GEN_DIR/merged.profdata
GEN_BIN=$GEN_DIR/release/gx-bench
USE_BIN=$OUT_DIR/release/gx-bench
SCRATCH=$ROOT/target/bench-scratch/pgo

# The two seed ranges. They must stay disjoint: a measured game the profile trained
# on reports the profile, not the code (tools/bench/test_pgo.py checks this).
TRAIN_FIRST=1
TRAIN_GAMES=${GX_PGO_TRAIN_GAMES:-300}
MEASURE_FIRST=5001
MEASURE_GAMES=${GX_PGO_MEASURE_GAMES:-400}
MEASURE_LAST=$((MEASURE_FIRST + MEASURE_GAMES - 1))

DRY=0
MODE=build
case "$GEN_DIR" in
"" | /)
	echo "pgo: GX_PGO_GEN_DIR must be a directory (it is cleared on every run)" >&2
	exit 2
	;;
esac
case "${1:-}" in
--dry-run) DRY=1 ;;
--measure) MODE=measure ;;
-h | --help)
	sed -n '2,36p' "$0" | sed 's/^# \{0,1\}//'
	exit 0
	;;
"") ;;
*)
	echo "pgo: unknown argument '$1' (try --help)" >&2
	exit 2
	;;
esac

# A step or a plan line: stdout in a dry run (the whole plan, in order), stderr otherwise.
note() {
	if [ "$DRY" = 1 ]; then
		printf '%s\n' "$*"
	else
		printf 'pgo: %s\n' "$*" >&2
	fi
}

# Runs a command, or prints it and does not run it (--dry-run). Every command the
# script runs goes through here, so a dry run is the whole plan.
run() {
	if [ "$DRY" = 1 ]; then
		printf '%s\n' "$*"
		return 0
	fi
	"$@"
}

# One training run: the same instrumented binary, its own profile file (the runtime
# appends the pid to the name), and its output in a log beside the profiles (the
# seeded games print a trace per game, which is not worth the terminal).
PROFILE_RUNS=0
profile_run() {
	local log
	PROFILE_RUNS=$((PROFILE_RUNS + 1))
	log=$GEN_DIR/logs/run-$PROFILE_RUNS.log
	if [ "$DRY" = 1 ]; then
		printf 'env LLVM_PROFILE_FILE=%s %s\n' "$PROF_DIR/gx-bench-%p-%m.profraw" "$*"
		return 0
	fi
	printf 'pgo:   %s\n' "$*" >&2
	if ! env "LLVM_PROFILE_FILE=$PROF_DIR/gx-bench-%p-%m.profraw" "$@" >"$log" 2>&1; then
		echo "pgo: training run failed; the last lines of $log:" >&2
		tail -n 5 "$log" >&2
		return 1
	fi
}

# The gated rows as `bench<TAB>seats<TAB>count`, from gate-rows.json and run.py's COUNTS
# (one source of truth for the counts, so a row added there is trained on here). Each row
# is trained at both of its counts: the gate compares the difference of two counts, which
# is the marginal cost at the large one, and training only the small count over-weights a
# row's setup in the profile.
gate_rows() {
	(cd "$ROOT" && python3 - <<'PY'
import json
import sys

sys.path.insert(0, "tools/bench")
import run  # noqa: E402

for key in json.load(open("tools/bench/gate-rows.json"))["rows"]:
    bench, seats = key.split("@")
    for n in run.COUNTS.get(bench, (100, 500)):
        print(bench, seats, n, sep="\t")
PY
	)
}

# llvm-profdata of the pinned toolchain: rustup's llvm-tools component, else a clear stop.
find_profdata() {
	local sysroot host
	sysroot=$(rustc --print sysroot)
	host=$(rustc -vV | sed -n 's/^host: //p')
	if [ -x "$sysroot/lib/rustlib/$host/bin/llvm-profdata" ]; then
		printf '%s\n' "$sysroot/lib/rustlib/$host/bin/llvm-profdata"
		return 0
	fi
	echo "pgo: llvm-profdata is not installed for $host." >&2
	echo "pgo: install it with: rustup component add llvm-tools" >&2
	return 1
}

# Callgrind's whole-run instruction count of `BIN ARGS...`, from the run's own summary line.
cg_ir() {
	local bin=$1 tag out
	shift
	tag=$(printf '%s' "$bin" | tr -c 'A-Za-z0-9' '_')
	out=$SCRATCH/$tag.cg
	mkdir -p "$SCRATCH"
	env -i PATH=/usr/bin:/bin valgrind --tool=callgrind --cache-sim=no --vgdb=no \
		--callgrind-out-file="$out" "$bin" "$@" >/dev/null 2>&1
	sed -n 's/^summary: //p' "$out" | head -1
}

# The measure corpus: seeds MEASURE_FIRST.., never a training seed. One line per binary
# and the difference; report-only, so a missing valgrind or release build skips.
measure() {
	local release=$ROOT/target/release/gx-bench base pgo pct
	if ! command -v valgrind >/dev/null; then
		echo "pgo: measure skipped: no valgrind" >&2
		return 0
	fi
	if [ ! -x "$USE_BIN" ]; then
		echo "pgo: measure: no $USE_BIN; run tools/bench/pgo.sh first" >&2
		return 1
	fi
	echo "pgo: measure: $MEASURE_GAMES seeded games at seeds $MEASURE_FIRST..$MEASURE_LAST"
	pgo=$(cg_ir "$USE_BIN" --random-game "$MEASURE_FIRST" "$MEASURE_GAMES")
	if [ ! -x "$release" ]; then
		echo "pgo: measure: pgo Ir $pgo (no $release to compare against)" >&2
		return 0
	fi
	base=$(cg_ir "$release" --random-game "$MEASURE_FIRST" "$MEASURE_GAMES")
	pct=$(awk -v a="$base" -v b="$pgo" 'BEGIN { printf "%+.1f%%", (b - a) * 100 / a }')
	printf 'release  Ir %s\npgo      Ir %s  (%s)\n' "$base" "$pgo" "$pct"
}

if [ "$MODE" = measure ]; then
	measure
	exit 0
fi

PROFDATA_BIN=$(find_profdata) || exit 1

note "1/4 instrumented build into $GEN_DIR"
if [ "$DRY" != 1 ]; then
	# A rerun against an old profile set would merge a previous build's counts into this one.
	rm -rf "$PROF_DIR" "$GEN_DIR/logs"
	mkdir -p "$PROF_DIR" "$GEN_DIR/logs"
fi
run env "RUSTFLAGS=-Cprofile-generate=$PROF_DIR" \
	cargo build --profile release --target-dir "$GEN_DIR" -p gx-bench --bin gx-bench

note "2/4 training: $TRAIN_GAMES games from seed $TRAIN_FIRST, the pinned id decks, and the gated rows at both counts"
profile_run "$GEN_BIN" --random-game "$TRAIN_FIRST" "$TRAIN_GAMES"
profile_run "$GEN_BIN" real_cmdr_whole "$TRAIN_GAMES" 4
while IFS=$'\t' read -r bench seats low; do
	profile_run "$GEN_BIN" "$bench" "$low" "$seats"
done < <(gate_rows)

note "3/4 merge the profiles into $PROFDATA"
if [ "$DRY" = 1 ]; then
	run "$PROFDATA_BIN" merge -sparse -o "$PROFDATA" "$PROF_DIR/"'*.profraw'
else
	if ! compgen -G "$PROF_DIR/*.profraw" >/dev/null; then
		echo "pgo: no profiles under $PROF_DIR: the instrumented runs wrote none" >&2
		exit 1
	fi
	"$PROFDATA_BIN" merge -sparse -o "$PROFDATA" "$PROF_DIR"/*.profraw
fi

note "4/4 optimised build into $OUT_DIR"
if [ "$DRY" != 1 ]; then
	# The flags name the profile by path, so cargo cannot see the merged data change: a fresh
	# directory is what makes a rerun compile against this run's profiles.
	rm -rf "$OUT_DIR"
fi
run env "RUSTFLAGS=-Cprofile-use=$PROFDATA" \
	cargo build --profile release --target-dir "$OUT_DIR" -p gx-bench --bin gx-bench

# The measure corpus, for a throughput check on games the profile never saw (pgo.sh --measure).
note "# measure on unseen seeds: gx-bench --random-game $MEASURE_FIRST $MEASURE_GAMES (seeds $MEASURE_FIRST..$MEASURE_LAST), under Callgrind via pgo.sh --measure"

if [ "$DRY" = 1 ]; then
	printf '%s\n' "$USE_BIN"
else
	echo "pgo: binary $USE_BIN" >&2
	printf '%s\n' "$USE_BIN"
fi
