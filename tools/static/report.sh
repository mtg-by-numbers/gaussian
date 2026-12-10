#!/usr/bin/env bash
# Report-only static checks: they print and never fail. Not part of tools/gate.sh;
# CI runs them in the `report` job (.github/workflows/report.yml), not a required check.
#
#   tools/static/report.sh [coverage|mutants|mutants-sweep|advisories|headroom|all]   # default: all
#
#   coverage       cargo-llvm-cov over the workspace's tests, lines covered per crate
#   mutants        cargo-mutants over core crate changes since the merge base with
#                  BASE (default origin/main), at most MUTANTS_MAX mutants, judged by
#                  `cargo test -p gx-scenario --test tests real::`
#   mutants-sweep  rotating whole-engine sweep over crates/gx-core/src and
#                  crates/gx-view/src, shard K/N derived from HEAD's committer date
#                  (N=${MUTANTS_SWEEP_SHARDS:-48}), judged by `gx-scenario --test tests real::`
#   advisories     cargo-deny's advisory database (needs the network)
#   headroom       tracked .rs files within 50 lines of the 750-line cap, and those over it
#
# REPORT_DIFF=FILE gives mutants a diff to use instead of asking git for one;
# REPORT_HEAD_TIME=EPOCH overrides HEAD's committer timestamp for mutants-sweep;
# REPORT_OUT=DIR overrides the output directory (default target/static-report);
# REPORT_COVERAGE_LCOV=FILE overrides the all-inputs LCOV used to classify survivors;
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
mkdir -p "$OUT"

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

coverage() {
	echo "== coverage [tier: report]"
	cargo llvm-cov --quiet --workspace --json --summary-only --output-path "$OUT/coverage.json" >"$OUT/coverage.log" 2>&1 || {
		tail -20 "$OUT/coverage.log"
		return 0
	}
	python3 - "$OUT/coverage.json" "$PWD" <<'EOF'
import json, sys
data, root = json.load(open(sys.argv[1])), sys.argv[2].rstrip("/") + "/"
per = {}
for f in data["data"][0]["files"]:
    name = f["filename"].removeprefix(root)
    if not name.startswith("crates/"):
        continue
    crate = name.split("/")[1]
    lines = f["summary"]["lines"]
    c, n = per.get(crate, (0, 0))
    per[crate] = (c + lines["covered"], n + lines["count"])
for crate, (c, n) in sorted(per.items()):
    print(f"coverage: {crate:12} {c:6}/{n:<6} lines {100 * c / n if n else 0:5.1f}%")
t = data["data"][0]["totals"]["lines"]
print(f"coverage: total        {t['covered']:6}/{t['count']:<6} lines {t['percent']:5.1f}%")
EOF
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
	export TMPDIR=$SCRATCH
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
	local crates n shards shard_count
	crates=$(grep -oE '^\+\+\+ b/crates/[^/]+' "$diff" | sort -u | sed 's|.*/||' | tr '\n' ' ')
	echo "mutants: changed crates: $crates"
	n=$(cargo mutants --in-diff "$diff" --list 2>/dev/null | wc -l)
	if [ "$n" -eq 0 ]; then
		echo "mutants: 0 mutants in the diff; nothing to mutate"
		return 0
	fi
	shards=$(((n + MUTANTS_MAX - 1) / MUTANTS_MAX))
	[ "$shards" -ge 1 ] || shards=1
	shard_count=$(((n + shards - 1) / shards))
	echo "mutants: $n mutants in the diff; running shard 0/$shards (at most $MUTANTS_MAX)"
	run_mutants_corpus "0/$shards" "$shard_count" --in-diff "$diff"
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

headroom() {
	echo "== headroom [tier: report]"
	python3 -I tools/static/headroom.py || true
}

[ -n "${REPORT_NO_TOOLS:-}" ] || tools/static/tools.sh report || echo "report: a report tool is missing; its section may fail"
case "${1:-all}" in
coverage) coverage ;;
mutants) mutants ;;
mutants-sweep) mutants_sweep ;;
advisories) advisories ;;
headroom) headroom ;;
all)
	coverage
	mutants
	advisories
	headroom
	;;
*) echo "usage: tools/static/report.sh [coverage|mutants|mutants-sweep|advisories|headroom|all]" ;;
esac
echo "report: done (report-only; never fails)"
exit 0
