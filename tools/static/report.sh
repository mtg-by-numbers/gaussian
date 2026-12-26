#!/usr/bin/env bash
# Report-only static checks: findings print and never fail; the mutants and the checkers fail when they
# ran next to nothing (below). Not part of tools/gate.sh; CI runs them in the `report` workflow
# (.github/workflows/report.yml), not a required check.
#
#   tools/static/report.sh [coverage|mutants|mutants-sweep|advisories|headroom|hotspots|defects|all]   # default: all
#
#   coverage       cargo-llvm-cov over one of 12 fixed groups of the workspace's crates, named in the
#                  output; by hand only (`pins.yml` measures coverage in CI). Fails on timeout, tool error, or 0 lines measured (#6579).
#                  REPORT_COVERAGE_SHARD=K or REPORT_COVERAGE_CRATES="a b" overrides the rotation.
#   mutants        cargo-mutants over core crate changes since the merge base with
#                  BASE (default origin/main): every Nth of them, at most MUTANTS_MAX (shard
#                  MUTANTS_SHARD_INDEX, default 0), judged by `cargo test -p gx-scenario --test
#                  tests real::`. Under 25% of those tested fails (#6579); survivors never do.
#                  REPORT_IN_PLACE=1 mutates this checkout, a CI job's, and so keeps its build;
#                  else a scratch copy builds everything again.
#   mutants-sweep  rotating whole-engine sweep over crates/gx-core/src and
#                  crates/gx-view/src, shard K/N derived from HEAD's committer date
#                  (N=${MUTANTS_SWEEP_SHARDS:-48}), judged by `gx-scenario --test tests real::`
#   advisories     cargo-deny's advisory database (needs the network)
#   headroom       tracked .rs files within 50 lines of the 750-line warning, and those over it
#   hotspots       .rs files 40+ merged PRs touched or with 3+ conflicting main merges in 14 days (HOT: split or
#                  restructure), 20+ or 2+ (WATCH); fetches the window's refs/pull/N/head (D-SIZE-1219)
#   defects        monthly (not in `all`): the defect rate of the last 30 days' merged PRs by production lines
#                  (their texts through `gh pr list`; without gh, commit messages: a lower bound);
#                  BACK-TO-750 when those over 750 are bad twice as often as the rest (D-SIZE-1219)
#   checkers-build builds gx-template, gx-bench and offers in Cargo.toml's `fast` profile (release
#                  optimisation without fat LTO: about 90 s cold, where the LTO release build passed
#                  its deadline every run; #6579); REPORT_NO_BUILD=1 skips it
#   relations      `gx-template --relations --out DIR`: every passing scenario with its seats moved round
#                  and with one irrelevant card added (#4377)
#   offers         the dead-end check of `offers` over the deck lists of crates/gx-bench/tests/m1, a fixed
#                  sample of decisions (#4458)
#   cmdr-check     `gx-bench --cmdr-table check` over four of those lists
#   checkers-summary  one line over the three steps' results
#   (`checkers` runs the build, the three steps and the summary; `all` does not.) Each of the three prints
#   one `checker NAME: STATUS findings=N new=M` line (STATUS: OK, FINDINGS, SKIP, STOPPED, ERROR); a finding
#   whose key is not in $REPORT_PREV/NAME.keys (the last run's artifact) also prints `NEW NAME: KEY`. A
#   missing card-data release prints SKIP and the summary counts it. Findings never fail; failing cases and
#   logs are written under $REPORT_OUT/checkers, the job's artifact. What runs nothing fails (exit 1,
#   #6579): a build that leaves a binary missing, a step whose binary is missing, and a summary with
#   0 steps ran.
#
# REPORT_DIFF=FILE gives mutants a diff to use instead of asking git for one;
# REPORT_HEAD_TIME=EPOCH overrides HEAD's committer timestamp for mutants-sweep;
# REPORT_OUT=DIR overrides the output directory (default target/static-report);
# REPORT_COVERAGE_LCOV=FILE overrides the all-inputs LCOV used to classify survivors;
# REPORT_PREV=DIR holds the last run's checkers artifact (default $REPORT_OUT/previous);
# REPORT_BIN=DIR holds the checker binaries (default $CARGO_TARGET_DIR/fast, else target/fast); the deadlines in seconds are
# COVERAGE_DEADLINE (480), CHECKERS_BUILD_DEADLINE (240), RELATIONS_DEADLINE (300), OFFERS_DEADLINE (90), CMDR_DEADLINE (40), and
# OFFERS_ARGS is the fixed sample of decisions (default `--seeds 16 --every 1 --turns 12 --budget 300`);
# REPORT_NO_TOOLS=1 skips the tool install (the tests set it).
#
# cargo-mutants copies the whole source tree into $TMPDIR before it builds, and /tmp can be RAM on
# a CI host; a run cancelled or killed mid-way never removes its copy.
# So mutants gets a scratch directory on disk under target/ (REPORT_SCRATCH), sweeps what earlier
# killed runs left there, removes its own copy on exit and on SIGTERM/SIGINT, and sweeps leaked
# copies in LEGACY_TMP (default /tmp) that no process is using. A SIGKILL leaves its copy for the
# next run's sweep.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
OUT=${REPORT_OUT:-target/static-report}
BASE=${BASE:-origin/main}
MUTANTS_MAX=${MUTANTS_MAX:-150}
MUTANTS_SWEEP_SHARDS=${MUTANTS_SWEEP_SHARDS:-48}
MUTANTS_DEADLINE=${MUTANTS_DEADLINE:-480}
SCRATCH=${REPORT_SCRATCH:-$PWD/target/mutants-scratch}
LEGACY_TMP=${LEGACY_TMP:-/tmp}
MUTANTS_PID=
FAILED=
mkdir -p "$OUT"

# fail_line TEXT: the hard failure of a part that ran nothing (#6579): prints TEXT (an error annotation in Actions)
# and makes the script exit 1 at its end.
fail_line() {
	FAILED=1
	if [ "${GITHUB_ACTIONS:-}" = true ]; then echo "::error title=report::$1"; else echo "$1"; fi
}

# Remove cargo-mutants' copies of the tree from the scratch directory.
sweep_scratch() {
	[ -d "$SCRATCH" ] || return 0
	find "$SCRATCH" -mindepth 1 -maxdepth 1 -name 'cargo-mutants-*' -exec rm -rf {} + 2>/dev/null
	return 0
}

# Remove leaked cargo-mutants-<this repo>-XXXXXX.tmp copies in LEGACY_TMP that no process works in.
sweep_legacy() {
	local d p busy n=0 repo
	repo=$(basename "$PWD")
	for d in "$LEGACY_TMP"/cargo-mutants-"$repo"-??????.tmp; do
		[ -d "$d" ] || continue
		busy=
		for p in /proc/[0-9]*/cwd; do
			case "$(readlink "$p" 2>/dev/null)" in
			"$d" | "$d"/*)
				busy=1
				break
				;;
			esac
		done
		[ -n "$busy" ] && continue
		rm -rf "$d" && n=$((n + 1))
	done
	echo "mutants: removed $n leaked scratch copies from $LEGACY_TMP"
}

# Stop the running cargo-mutants (its whole process group), quickly, then remove its copy.
# shellcheck disable=SC2329  # run from the traps set in mutants()
cleanup_mutants() {
	trap - EXIT INT TERM
	if [ -n "$MUTANTS_PID" ]; then
		kill -TERM -- "-$MUTANTS_PID" 2>/dev/null || kill -TERM "$MUTANTS_PID" 2>/dev/null
		sleep 0.2
		kill -KILL -- "-$MUTANTS_PID" 2>/dev/null || kill -KILL "$MUTANTS_PID" 2>/dev/null
		MUTANTS_PID=
	fi
	sweep_scratch
}

# Twelve fixed shards covering all 23 workspace crates (Cargo.toml [workspace] members):
# heavy crates run alone; lighter crates are grouped so each shard fits a 10-minute cap (#6579).
COVERAGE_SHARDS=(
	"gx-core"
	"gx-scenario"
	"gx-front"
	"gx-compile"
	"gx-search"
	"gx-bench"
	"gx-view"
	"gx-train"
	"gx-server gx-web gx-client"
	"gx-state gx-prog gx-alloc gx-simd"
	"gx-run gx-infer"
	"gx-oracle gx-encode gx-policy gx-blob gx-log gx-ir"
)

coverage() {
	echo "== coverage [tier: report]"
	local n_shards=${#COVERAGE_SHARDS[@]} crates="" label="" k="" ct slot
	if [ -n "${REPORT_COVERAGE_CRATES:-}" ]; then
		crates=$REPORT_COVERAGE_CRATES
		label="crates: $crates"
	else
		if [ -n "${REPORT_COVERAGE_SHARD:-}" ]; then
			k=${REPORT_COVERAGE_SHARD%%/*}
			if ! [[ "$k" =~ ^[0-9]+$ ]] || [ "$k" -ge "$n_shards" ]; then
				fail_line "coverage: FAIL: invalid REPORT_COVERAGE_SHARD='$REPORT_COVERAGE_SHARD' (want 0..$((n_shards - 1)))"
				return 0
			fi
		else
			if [ -n "${REPORT_HEAD_TIME:-}" ]; then
				ct=$REPORT_HEAD_TIME
			else
				ct=$(git show -s --format=%ct HEAD 2>/dev/null || echo 0)
			fi
			[[ "$ct" =~ ^[0-9]+$ ]] || ct=0
			slot=$((ct / 10800))
			k=$((slot % n_shards))
		fi
		crates=${COVERAGE_SHARDS[$k]}
		label="shard $k/$n_shards (crates: $crates)"
	fi
	echo "coverage: $label"
	local pkg_args=() c
	for c in $crates; do
		pkg_args+=(-p "$c")
	done
	if [ "${#pkg_args[@]}" -eq 0 ]; then
		fail_line "coverage: FAIL: no crates selected ($label)"
		return 0
	fi
	local secs=${COVERAGE_DEADLINE:-480} rc=0 t0=$SECONDS
	rm -f "$OUT/coverage.json" "$OUT/coverage.log"
	if [ "$secs" -gt 0 ] && command -v timeout >/dev/null 2>&1; then
		timeout --signal=TERM --kill-after=20 "$secs" \
			env CARGO_INCREMENTAL=0 cargo llvm-cov --quiet "${pkg_args[@]}" --json --summary-only --output-path "$OUT/coverage.json" \
			>"$OUT/coverage.log" 2>&1 || rc=$?
	else
		CARGO_INCREMENTAL=0 cargo llvm-cov --quiet "${pkg_args[@]}" --json --summary-only --output-path "$OUT/coverage.json" \
			>"$OUT/coverage.log" 2>&1 || rc=$?
	fi
	case $rc in
	0) ;;
	124 | 137 | 143)
		tail -20 "$OUT/coverage.log"
		fail_line "coverage: FAIL: stopped at the ${secs}s deadline ($label)"
		return 0
		;;
	*)
		tail -20 "$OUT/coverage.log"
		fail_line "coverage: FAIL: cargo llvm-cov exit $rc ($label)"
		return 0
		;;
	esac
	python3 - "$OUT/coverage.json" "$PWD" <<'EOF' || {
import json, sys
try:
    data = json.load(open(sys.argv[1], encoding="utf-8"))
except (OSError, ValueError) as err:
    print(f"coverage: bad json ({err})", file=sys.stderr)
    sys.exit(2)
root = sys.argv[2].rstrip("/") + "/"
entries = data.get("data") or []
if not entries:
    sys.exit(2)
per = {}
for f in entries[0].get("files") or []:
    name = f["filename"].removeprefix(root)
    if not name.startswith("crates/"):
        continue
    crate = name.split("/")[1]
    lines = f["summary"]["lines"]
    c, n = per.get(crate, (0, 0))
    per[crate] = (c + lines["covered"], n + lines["count"])
t = (entries[0].get("totals") or {}).get("lines") or {}
total_count = int(t.get("count", 0) or 0)
if total_count <= 0 or not per:
    sys.exit(2)
for crate, (c, n) in sorted(per.items()):
    print(f"coverage: {crate:12} {c:6}/{n:<6} lines {100 * c / n if n else 0:5.1f}%")
print(f"coverage: total        {t['covered']:6}/{t['count']:<6} lines {t['percent']:5.1f}%")
EOF
		fail_line "coverage: FAIL: 0 lines measured ($label)"
		return 0
	}
	echo "coverage: done ($label, $((SECONDS - t0))s)"
}

# Run a command in its own process group under an inner deadline, redirecting to a log file.
run_with_deadline() {
	local secs=$1 log=$2
	shift 2
	local cmd=("$@")
	if [ "$secs" -gt 0 ] && command -v timeout >/dev/null 2>&1; then
		cmd=(timeout --signal=TERM --kill-after=20 "$secs" "${cmd[@]}")
	fi
	# In the background, so a signal is handled at once rather than after the run; its own
	# process group, so the cleanup stops cargo's children too.
	if command -v setsid >/dev/null 2>&1; then
		setsid "${cmd[@]}" >"$log" 2>&1 &
	else
		"${cmd[@]}" >"$log" 2>&1 &
	fi
	MUTANTS_PID=$!
	wait "$MUTANTS_PID"
	local rc=$?
	MUTANTS_PID=
	return "$rc"
}

# Join missed.txt survivors to corpus line coverage when an LCOV file is available.
classify_mutants_coverage() {
	local missed="$OUT/mutants.out/missed.txt"
	[ -f "$missed" ] || return 0
	if [ -n "${REPORT_COVERAGE_LCOV:-}" ]; then
		if [ -f "$REPORT_COVERAGE_LCOV" ]; then
			python3 -I tools/coverage/coverage.py mutants \
				--missed "$missed" \
				--lcov "$REPORT_COVERAGE_LCOV" || true
		else
			echo "mutants: no coverage data; survivors not classified"
		fi
		return 0
	fi
	local f has_lcov=0
	for f in target/coverage/*/all.lcov; do
		if [ -f "$f" ]; then
			has_lcov=1
			break
		fi
	done
	if [ "$has_lcov" -eq 1 ]; then
		python3 -I tools/coverage/coverage.py mutants --missed "$missed" || true
	else
		echo "mutants: no coverage data; survivors not classified"
	fi
}

# Run baseline (`cargo test -p gx-scenario --test tests real::`), then cargo-mutants judged by the
# scenario corpus (`--test-package gx-scenario --cargo-arg=--test --cargo-arg=tests
# --cargo-test-arg=real::`: `real` is a module of the crate's one test binary).
# cargo-mutants 27.1.0 ignores `--test-package` during its own Baseline scenario (running the
# mutated crate instead, which has no `real` target), so we verify the unmutated corpus
# baseline ourselves and pass `--baseline skip` to cargo-mutants.
run_mutants_corpus() {
	local shard=$1 expected=$2
	shift 2
	local t0=$SECONDS
	rm -rf "$OUT/mutants.out" "$OUT/mutants.out.old" "$OUT/baseline.log" "$OUT/mutants.log"
	mkdir -p "$SCRATCH"
	sweep_scratch
	sweep_legacy
	export TMPDIR=$SCRATCH CARGO_INCREMENTAL=0
	trap cleanup_mutants EXIT
	trap 'cleanup_mutants; exit 143' TERM
	trap 'cleanup_mutants; exit 130' INT

	local rem base_rc=0
	rem=$((MUTANTS_DEADLINE - (SECONDS - t0)))
	[ "$rem" -gt 0 ] || rem=1
	run_with_deadline "$rem" "$OUT/baseline.log" cargo test -p gx-scenario --test tests real::
	base_rc=$?
	if [ "$base_rc" -ne 0 ]; then
		sweep_scratch
		python3 -I tools/static/mutants_report.py \
			--out-dir "$OUT" \
			--shard "$shard" \
			--expected "$expected" \
			--baseline-failed \
			--tsv "$OUT/mutants-survivors.tsv"
		return 0
	fi

	rem=$((MUTANTS_DEADLINE - (SECONDS - t0)))
	local rc=0 extra=()
	if [ "$rem" -le 0 ]; then
		extra+=(--timed-out)
	else
		run_with_deadline "$rem" "$OUT/mutants.log" \
			cargo mutants "$@" \
			--shard "$shard" \
			--timeout 120 \
			--baseline skip \
			--test-package gx-scenario \
			--cargo-arg=--test \
			--cargo-arg=tests \
			--cargo-test-arg=real:: \
			--output "$OUT"
		rc=$?
		if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ] || [ "$rc" -eq 143 ]; then
			extra+=(--timed-out)
		fi
	fi
	sweep_scratch
	python3 -I tools/static/mutants_report.py \
		--out-dir "$OUT" \
		--shard "$shard" \
		--expected "$expected" \
		--tsv "$OUT/mutants-survivors.tsv" \
		"${extra[@]}"
	classify_mutants_coverage
}

mutants() {
	echo "== mutants [tier: report]"
	local diff=${REPORT_DIFF:-$OUT/mutants.diff}
	if [ -z "${REPORT_DIFF:-}" ]; then
		local base
		base=$(git merge-base HEAD "$BASE" 2>/dev/null) || {
			echo "mutants: no merge base with $BASE; skipped"
			return 0
		}
		git diff "$base" -- \
			'crates/gx-core/src/*.rs' \
			'crates/gx-view/src/*.rs' \
			'crates/gx-state/src/*.rs' \
			'crates/gx-prog/src/*.rs' >"$diff"
	fi
	if [ ! -s "$diff" ]; then
		echo "mutants: no core Rust change since the merge base; nothing to mutate"
		return 0
	fi
	local crates n shards shard_count idx=${MUTANTS_SHARD_INDEX:-0} pkg_args=() c
	crates=$(grep -oE '^\+\+\+ b/crates/[^/]+' "$diff" | sort -u | sed 's|.*/||' | tr '\n' ' ')
	echo "mutants: changed crates: $crates"
	for c in $crates; do
		pkg_args+=(-p "$c")
	done
	if ! [[ "$idx" =~ ^[0-9]+$ ]]; then
		fail_line "mutants: FAIL: invalid MUTANTS_SHARD_INDEX='$idx'"
		return 0
	fi
	n=$(cargo mutants --in-diff "$diff" "${pkg_args[@]}" --list 2>/dev/null | wc -l)
	if [ "$n" -eq 0 ]; then
		echo "mutants: 0 mutants in the diff; nothing to mutate"
		return 0
	fi
	shards=$(((n + MUTANTS_MAX - 1) / MUTANTS_MAX))
	[ "$shards" -ge 1 ] || shards=1
	if [ "$idx" -ge "$shards" ]; then
		echo "mutants: $n mutants in the diff; shard $idx/$shards has no mutants (covered by earlier shards)"
		printf 'status=none-tested\ntried=0\nsurvived=0\nexpected=0\n' >"$OUT/mutants-summary.txt"
		return 0
	fi
	shard_count=$(((n - idx + shards - 1) / shards))
	echo "mutants: $n mutants in the diff; testing $shard_count, spread evenly (shard $idx/$shards)"
	local args=(--in-diff "$diff" "${pkg_args[@]}" --sharding=round-robin) tried
	[ -z "${REPORT_IN_PLACE:-}" ] || args+=(--in-place)
	run_mutants_corpus "$idx/$shards" "$shard_count" "${args[@]}"
	tried=$(sed -n 's/^tried=//p' "$OUT/mutants-summary.txt")
	[ $((${tried:-0} * 4)) -ge "$shard_count" ] || fail_line "mutants: FAIL: ${tried:-0} of $shard_count mutants tested, under 25%"
}

mutants_sweep() {
	echo "== mutants-sweep [tier: report]"
	local n_shards=${MUTANTS_SWEEP_SHARDS:-48}
	if ! [[ "$n_shards" =~ ^[1-9][0-9]*$ ]]; then
		echo "mutants-sweep: invalid MUTANTS_SWEEP_SHARDS=$n_shards; skipped"
		return 0
	fi
	local ct
	if [ -n "${REPORT_HEAD_TIME:-}" ]; then
		ct=$REPORT_HEAD_TIME
	else
		ct=$(git show -s --format=%ct HEAD 2>/dev/null) || {
			echo "mutants-sweep: cannot read HEAD committer date; skipped"
			return 0
		}
	fi
	if ! [[ "$ct" =~ ^[0-9]+$ ]]; then
		echo "mutants-sweep: invalid HEAD committer timestamp '$ct'; skipped"
		return 0
	fi
	local days k shard total shard_count
	days=$((ct / 86400))
	k=$((days % n_shards))
	shard="$k/$n_shards"
	local scope=(-p gx-core -p gx-view --file 'crates/gx-core/src/**' --file 'crates/gx-view/src/**')
	total=$(cargo mutants "${scope[@]}" --list 2>/dev/null | wc -l)
	shard_count=$(cargo mutants "${scope[@]}" --shard "$shard" --list 2>/dev/null | wc -l)
	echo "mutants-sweep: HEAD day $days -> shard $shard ($shard_count of $total mutants in gx-core/src and gx-view/src)"
	if [ "$shard_count" -eq 0 ]; then
		echo "mutants-sweep: 0 mutants in shard $shard; nothing to mutate"
		return 0
	fi
	run_mutants_corpus "$shard" "$shard_count" "${scope[@]}"
}

advisories() {
	echo "== advisories [tier: report]"
	cargo deny --log-level error --config "$PWD/deny.toml" check advisories && echo "advisories: none"
}

CHK=$OUT/checkers
PREV=${REPORT_PREV:-$OUT/previous}
BIN=${REPORT_BIN:-${CARGO_TARGET_DIR:-$PWD/target}/fast}
CHECKER_BINS=(gx-template offers gx-bench)
LISTS=crates/gx-bench/tests/m1
OFFERS_ARGS=${OFFERS_ARGS:---seeds 16 --every 1 --turns 12 --budget 300}

checkers_build() {
	echo "== checkers-build [tier: report]"
	[ -z "${REPORT_NO_BUILD:-}" ] || return 0
	local secs=${CHECKERS_BUILD_DEADLINE:-240} t0=$SECONDS rc=0 b missing=()
	mkdir -p "$CHK"
	# CARGO_INCREMENTAL=0 lets sccache cache the fast profile (Cargo.toml sets incremental = true).
	# RUST_MIN_STACK=33554432 avoids an LLVM ScalarEvolution stack overflow in rustc 1.98 on gx-scenario (#6579).
	timeout --signal=TERM --kill-after=10 "$secs" \
		env CARGO_INCREMENTAL=0 RUST_MIN_STACK="${RUST_MIN_STACK:-33554432}" \
		cargo build --profile fast -j "${GX_JOBS:-4}" -p gx-scenario --bin gx-template -p gx-bench --bin gx-bench --bin offers \
		>"$CHK/build.log" 2>&1 || rc=$?
	for b in "${CHECKER_BINS[@]}"; do [ -x "$BIN/$b" ] || missing+=("$b"); done
	if [ "$rc" -ne 0 ] || [ "${#missing[@]}" -gt 0 ]; then
		grep -E '^(error|note: rustc|help: .*RUST_MIN_STACK|sccache:)' "$CHK/build.log" 2>/dev/null | tail -10
		tail -3 "$CHK/build.log"
		local miss_note=""
		[ "${#missing[@]}" -eq 0 ] || miss_note="; no ${missing[*]} in $BIN"
		case $rc in
		124 | 137 | 143) fail_line "checkers-build: FAIL: stopped at the ${secs}s deadline${miss_note}" ;;
		*) fail_line "checkers-build: FAIL: cargo exit $rc${miss_note} (log: $CHK/build.log)" ;;
		esac
		return 0
	fi
	tail -3 "$CHK/build.log"
	echo "checkers-build: ${#CHECKER_BINS[@]} of ${#CHECKER_BINS[@]} binaries in $BIN ($((SECONDS - t0))s, cargo exit $rc)"
}

# Runs a checker binary to $CHK/NAME.log under its deadline; sets RC to its exit code.
checker_run() {
	local name=$1 secs=$2 bin=$3
	shift 3
	mkdir -p "$CHK"
	RC=0
	if [ ! -x "$BIN/$bin" ]; then
		RC=127
		return 0
	fi
	timeout --signal=TERM --kill-after=10 "$secs" "$BIN/$bin" "$@" >"$CHK/$name.log" 2>&1 || RC=$?
}

# checker_done NAME STATUS DETAIL: prints the one summary line and a NEW line for every key of
# $CHK/NAME.keys that the last run's artifact did not hold, and records "STATUS findings new".
checker_done() {
	local name=$1 status=$2 detail=$3 keys=$CHK/$1.keys n=0 new=0 basis=""
	mkdir -p "$CHK"
	if [ -s "$keys" ]; then
		sort -u -o "$keys" "$keys"
		n=$(wc -l <"$keys")
		if [ -f "$PREV/$name.keys" ]; then
			comm -23 "$keys" <(sort -u "$PREV/$name.keys") >"$CHK/$name.new"
		else
			cp "$keys" "$CHK/$name.new"
			basis=" (no earlier artifact)"
		fi
		new=$(wc -l <"$CHK/$name.new")
		sed "s/^/NEW $name: /" "$CHK/$name.new"
	fi
	[ "$status" != OK ] || [ "$n" -eq 0 ] || status=FINDINGS
	echo "checker $name: $status findings=$n new=$new$basis${detail:+ -- $detail}"
	echo "$status $n $new" >"$CHK/$name.status"
}

# Common ending of a checker step: statuses for a missing binary, a stop and a crash.
checker_end() {
	local name=$1 secs=$2 detail=$3
	case $RC in
	127)
		checker_done "$name" ERROR "no binary in $BIN (checkers-build first)"
		fail_line "checker $name: FAIL: no binary in $BIN; the step ran nothing"
		return 0
		;;
	124 | 137 | 143) checker_done "$name" STOPPED "stopped at the ${secs}s deadline; cut the sample, never the timeout"; return 0 ;;
	esac
	if grep -q '^[a-z_-]*: SKIP: ' "$CHK/$name.log"; then
		checker_done "$name" SKIP "$(grep -m1 '^[a-z_-]*: SKIP: ' "$CHK/$name.log" | cut -c1-160)"
		return 0
	fi
	if [ "$RC" -ne 0 ]; then
		checker_done "$name" ERROR "exit $RC: $(tail -1 "$CHK/$name.log" | cut -c1-160)"
		return 0
	fi
	checker_done "$name" OK "$detail"
}

relations() {
	echo "== relations [tier: report]"
	local secs=${RELATIONS_DEADLINE:-300}
	rm -rf "$CHK/relations" "$CHK/relations.keys" "$CHK/relations.log"
	checker_run relations "$secs" gx-template --relations --out "$CHK/relations"
	# stderr lines: `rotate: finding PATH (Rotate(1)): why`; the key leaves out the why.
	[ "$RC" -eq 127 ] || sed -nE 's/^(rotate|pad): finding (.*) \((.*)\): .*/\1 \2 \3/p' "$CHK/relations.log" >"$CHK/relations.keys"
	checker_end relations "$secs" "$(grep -E '^(rotate|pad): [0-9]+ of' "$CHK/relations.log" 2>/dev/null | tr '\n' ';' | cut -c1-200)"
}

offers() {
	echo "== offers [tier: report]"
	local secs=${OFFERS_DEADLINE:-90}
	rm -f "$CHK/offers.keys" "$CHK/offers.log" "$CHK/offers-hand.log"
	# The hand-made first position (#4456), then the sample over the lists; one log.
	checker_run offers-hand 20 offers --hand
	# shellcheck disable=SC2086  # OFFERS_ARGS is a word list
	checker_run offers "$secs" offers --lists "$LISTS" $OFFERS_ARGS
	[ ! -f "$CHK/offers-hand.log" ] || cat "$CHK/offers-hand.log" >>"$CHK/offers.log"
	# A fault is `FAIL seed= decision= action= card= board=[..]` then `  replay: offers --lists D --table T ...`.
	[ "$RC" -eq 127 ] || awk '
		/^(FAIL|ERROR) / { k = $1 " " $2 " " $3 " " $4 " " $5; next }
		/^  replay: / { t = ""; for (i = 1; i <= NF; i++) if ($i == "--table") t = " table=" $(i + 1); if (k != "") { print k t; k = "" } }
	' "$CHK/offers.log" >"$CHK/offers.keys"
	local skipped
	skipped=$(grep -c '^table [0-9]*: SKIP' "$CHK/offers.log" 2>/dev/null)
	checker_end offers "$secs" "$(grep '^offers: decisions=' "$CHK/offers.log" 2>/dev/null | tr '\n' ';' | cut -c1-200) tables_skipped=${skipped:-0}"
}

cmdr_check() {
	echo "== cmdr-check [tier: report]"
	local secs=${CMDR_DEADLINE:-40}
	rm -f "$CHK/cmdr.keys" "$CHK/cmdr.log"
	checker_run cmdr "$secs" gx-bench --cmdr-table check 1,2 "$LISTS"/001.ids.tsv "$LISTS"/002.ids.tsv "$LISTS"/004.ids.tsv "$LISTS"/005.ids.tsv
	# Success prints `views: N decisions, chars equal ...`; a failure is `... (seed, decision, slot)` or a text.
	if [ "$RC" -ne 0 ] && [ "$RC" -ne 127 ] && [ "$RC" -lt 124 ]; then
		grep -E 'cmdr_table|gx-bench' "$CHK/cmdr.log" | tail -1 | sed -E 's/[0-9]+ decisions//' | cut -c1-200 >"$CHK/cmdr.keys"
		[ -s "$CHK/cmdr.keys" ] || echo "cmdr-table check failed" >"$CHK/cmdr.keys"
	fi
	checker_end cmdr "$secs" "$(grep -m1 '^views:' "$CHK/cmdr.log" 2>/dev/null)"
}

checkers_summary() {
	echo "== checkers-summary [tier: report]"
	local f st n new ran=0 skip=0 stop=0 err=0 fnd=0 nw=0 total=0
	for f in relations offers cmdr; do
		total=$((total + 1))
		[ -f "$CHK/$f.status" ] || { err=$((err + 1)); continue; }
		read -r st n new <"$CHK/$f.status"
		case $st in
		SKIP) skip=$((skip + 1)) ;;
		STOPPED) stop=$((stop + 1)) ;;
		ERROR) err=$((err + 1)) ;;
		*) ran=$((ran + 1)) ;;
		esac
		fnd=$((fnd + n))
		nw=$((nw + new))
	done
	echo "checkers: $total steps, $ran ran, $skip SKIP, $stop stopped, $err not run, findings=$fnd new=$nw"
	[ "$ran" -gt 0 ] || fail_line "checkers-summary: FAIL: 0 of $total steps ran"
}

headroom() {
	echo "== headroom [tier: report]"
	python3 -I tools/static/headroom.py || true
}

hotspots() {
	echo "== hotspots [tier: report]"
	python3 -I tools/static/hotspots.py --ref "$BASE" --fetch || true
}

defects() {
	echo "== defects [tier: report]"
	python3 -I tools/static/defects.py --ref "$BASE" --gh || true
}

[ -n "${REPORT_NO_TOOLS:-}" ] || tools/static/tools.sh report || echo "report: a report tool is missing; its section may fail"
case "${1:-all}" in
coverage) coverage ;;
mutants) mutants ;;
mutants-sweep) mutants_sweep ;;
advisories) advisories ;;
headroom) headroom ;;
hotspots) hotspots ;;
defects) defects ;;
checkers-build) checkers_build ;;
relations) relations ;;
offers) offers ;;
cmdr-check) cmdr_check ;;
checkers-summary) checkers_summary ;;
checkers)
	checkers_build
	relations
	offers
	cmdr_check
	checkers_summary
	;;
all)
	coverage
	mutants
	advisories
	headroom
	hotspots
	;;
*) echo "usage: tools/static/report.sh [coverage|mutants|mutants-sweep|advisories|headroom|hotspots|defects|checkers|relations|offers|cmdr-check|all]" ;;
esac
if [ -n "$FAILED" ]; then
	echo "report: FAIL (a part ran next to nothing; findings alone never fail)"
	exit 1
fi
echo "report: done (report-only; never fails)"
exit 0
