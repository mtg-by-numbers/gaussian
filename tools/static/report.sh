#!/usr/bin/env bash
# Report-only static checks: they print and never fail. Not part of tools/gate.sh;
# CI runs them in the `report` job (.github/workflows/report.yml), not a required check.
#
#   tools/static/report.sh [coverage|mutants|advisories|all]   # default: all
#
#   coverage    cargo-llvm-cov over the workspace's tests, lines covered per crate
#   mutants     cargo-mutants over the code changed since the merge base with
#               BASE (default origin/main), at most MUTANTS_MAX mutants; prints survivors
#   advisories  cargo-deny's advisory database (needs the network)
#
# REPORT_DIFF=FILE gives mutants a diff to use instead of asking git for one; REPORT_NO_TOOLS=1
# skips the tool install (the tests set it).
#
# cargo-mutants copies the whole source tree into $TMPDIR before it builds, and /tmp can be RAM on
# a CI host; a run cancelled mid-way (the report job cancels in progress) never removes its copy.
# So mutants gets a scratch directory on disk under target/ (REPORT_SCRATCH), sweeps what earlier
# killed runs left there, removes its own copy on exit and on SIGTERM/SIGINT, and sweeps leaked
# copies in LEGACY_TMP (default /tmp) that no process is using. A SIGKILL leaves its copy for the
# next run's sweep.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
OUT=target/static-report
BASE=${BASE:-origin/main}
MUTANTS_MAX=${MUTANTS_MAX:-150}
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

mutants() {
	echo "== mutants [tier: report]"
	local diff=${REPORT_DIFF:-$OUT/mutants.diff}
	if [ -z "${REPORT_DIFF:-}" ]; then
		local base
		base=$(git merge-base HEAD "$BASE" 2>/dev/null) || {
			echo "mutants: no merge base with $BASE; skipped"
			return 0
		}
		git diff "$base" -- 'crates/*.rs' >"$diff"
	fi
	if [ ! -s "$diff" ]; then
		echo "mutants: no Rust change since the merge base; nothing to mutate"
		return 0
	fi
	mkdir -p "$SCRATCH"
	sweep_scratch
	sweep_legacy
	export TMPDIR=$SCRATCH
	trap cleanup_mutants EXIT
	trap 'cleanup_mutants; exit 143' TERM
	trap 'cleanup_mutants; exit 130' INT
	local crates n shards
	crates=$(grep -oE '^\+\+\+ b/crates/[^/]+' "$diff" | sort -u | sed 's|.*/||' | tr '\n' ' ')
	echo "mutants: changed crates: $crates"
	n=$(cargo mutants --in-diff "$diff" --list 2>/dev/null | wc -l)
	shards=$(((n + MUTANTS_MAX - 1) / MUTANTS_MAX))
	[ "$shards" -ge 1 ] || shards=1
	echo "mutants: $n mutants in the diff; running shard 0/$shards (at most $MUTANTS_MAX)"
	# In the background, so a signal is handled at once rather than after the run; its own
	# process group, so the cleanup stops cargo's children too.
	if command -v setsid >/dev/null 2>&1; then
		setsid cargo mutants --in-diff "$diff" --shard "0/$shards" --timeout 120 --output "$OUT" >"$OUT/mutants.log" 2>&1 &
	else
		cargo mutants --in-diff "$diff" --shard "0/$shards" --timeout 120 --output "$OUT" >"$OUT/mutants.log" 2>&1 &
	fi
	MUTANTS_PID=$!
	wait "$MUTANTS_PID"
	MUTANTS_PID=
	sweep_scratch
	tail -3 "$OUT/mutants.log"
	if [ -s "$OUT/mutants.out/missed.txt" ]; then
		echo "mutants: survivors (a test should have caught each):"
		sed 's/^/  /' "$OUT/mutants.out/missed.txt"
	else
		echo "mutants: no survivors"
	fi
}

advisories() {
	echo "== advisories [tier: report]"
	cargo deny --log-level error --config "$PWD/deny.toml" check advisories && echo "advisories: none"
}

[ -n "${REPORT_NO_TOOLS:-}" ] || tools/static/tools.sh report || echo "report: a report tool is missing; its section may fail"
case "${1:-all}" in
coverage) coverage ;;
mutants) mutants ;;
advisories) advisories ;;
all)
	coverage
	mutants
	advisories
	;;
*) echo "usage: tools/static/report.sh [coverage|mutants|advisories|all]" ;;
esac
echo "report: done (report-only; never fails)"
exit 0
