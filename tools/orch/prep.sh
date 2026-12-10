#!/usr/bin/env bash
# prep.sh: make one finished worktree ready to land: commit, rebase, set up, test, gate.
#
#   tools/orch/prep.sh [--onto OLD_BASE] [--no-test] [--no-gate] NAME [BASE] [MESSAGE]
#   tools/orch/prep.sh --help
#
#   NAME     the worktree $ORCH_WORKTREES/NAME; its branch must also be NAME
#   BASE     what to rebase onto (default $ORCH_BASE, origin/main); fetched first
#   MESSAGE  commit every tracked or new file (ignored files stay out) with it; empty or absent:
#            commit nothing (after a hand fix, amend yourself) and just rebase, test, gate
#   --onto OLD_BASE  the branch was built on an unmerged branch whose tip was OLD_BASE: move only
#            the commits after it (git rebase --onto BASE OLD_BASE)
#   --no-test, --no-gate  skip a step (for a docs-only change you have checked another way)
#
# Exit status: 0 ready to push; 2 usage or environment; 3 rebase conflict (the rebase is left in
# progress and the conflicted files are printed: resolve, `git add`, `git rebase --continue`, run
# prep again); 4 tests failed; 5 gate failed; 6 the gate rewrote tracked files (amend, run again).
# Logs: NAME/.spike/prep-{rebase,test,gate}.log. Run prep after EVERY rebase that brings in new main.
# Tests: the gate runs the suite (Bazel, cached). The tests that read the card data are skipped
# there, so prep runs just those through Cargo when Cargo.toml exists: the test files under
# crates/*/tests that mention `default_dir`, `ABSENT`, or `: SKIP:`, one
# `cargo test -p CRATE --test tests -- --nocapture FILE:: ...` per crate. It fails early (exit 4) when
# .cards/oracle-grammar/manifest.json is missing, and when a test's output logs a missing-release
# skip (`release absent`, `release is absent`, or `no card release`; a skip for missing data is a
# failure). Gate: tools/gate.sh.
# Card data: ORCH_CARD_DATA, a directory with a manifest.json, is linked at .cards/oracle-grammar
# when that is absent (no default; unset, tools/cards/fetch.sh or you provide it).
# Settings: tools/orch/lib.sh (ORCH_WORKTREES, ORCH_BASE, ORCH_RUN, ORCH_SETUP, ORCH_CARD_DATA, ORCH_GIT_*).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/orch/lib.sh
. "$HERE/lib.sh"

onto="" test=1 gate=1
while [ $# -gt 0 ]; do
	case "$1" in
	-h | --help) orch_help "$0"; exit 0 ;;
	--onto) [ $# -ge 2 ] || { echo "prep: --onto needs a commit" >&2; exit 2; }; onto=$2; shift 2 ;;
	--no-test) test=0; shift ;;
	--no-gate) gate=0; shift ;;
	-*) echo "prep: unknown option $1 (see --help)" >&2; exit 2 ;;
	*) break ;;
	esac
done
[ $# -ge 1 ] && [ $# -le 3 ] || { echo "usage: prep.sh [--onto OLD_BASE] [--no-test] [--no-gate] NAME [BASE] [MESSAGE]" >&2; exit 2; }
orch_init || exit 2
name=$1 base=${2:-$ORCH_BASE} msg=${3:-}
wt=$ORCH_WORKTREES/$name
cd "$wt" 2>/dev/null || { echo "prep: no worktree $wt" >&2; exit 2; }
[ "$(git branch --show-current)" = "$name" ] || { echo "prep: $wt is not on branch $name" >&2; exit 2; }
mkdir -p .spike

if [ -n "$msg" ]; then
	git add -A . && orch_git commit -q -m "$msg" || echo "prep: nothing to commit"
fi
git fetch -q "$ORCH_REMOTE" || { echo "prep: fetch from $ORCH_REMOTE failed" >&2; exit 2; }
if [ -n "$onto" ]; then
	set -- --onto "$base" "$onto"
else
	set -- "$base"
fi
if ! orch_git rebase "$@" >.spike/prep-rebase.log 2>&1; then
	echo "prep: REBASE CONFLICT in $name (rebase left in progress)"
	git diff --name-only --diff-filter=U
	exit 3
fi

setup=${ORCH_SETUP:-tools/cards/fetch.sh}
if [ "$setup" != none ] && [ -x "$setup" ]; then
	"$setup" >.spike/prep-setup.log 2>&1 || echo "prep: setup $setup failed (tests that need its data will skip); see .spike/prep-setup.log"
fi
if [ "$test" = 1 ] && [ -f Cargo.toml ]; then
	if [ -n "${ORCH_CARD_DATA:-}" ] && [ ! -e .cards/oracle-grammar ]; then
		mkdir -p .cards && ln -s "$ORCH_CARD_DATA" .cards/oracle-grammar
	fi
	[ -f .cards/oracle-grammar/manifest.json ] || {
		echo "prep: CARD DATA MISSING in $name (.cards/oracle-grammar/manifest.json; set ORCH_CARD_DATA or run the setup)"
		exit 4
	}
	mapfile -t datafiles < <(grep -lE 'default_dir|ABSENT|: SKIP:' crates/*/tests/*.rs crates/*/tests/*/*.rs 2>/dev/null | sort)
	mapfile -t datacrates < <(printf '%s\n' "${datafiles[@]+"${datafiles[@]}"}" | cut -d/ -f2 | sort -u)
	skip_re='release absent|release is absent|no card release'
	for dir in "${datacrates[@]}"; do
		[ -n "$dir" ] || continue
		targets=()
		for f in "${datafiles[@]}"; do
			# A file in a test subdirectory belongs to the module named by that directory; every
			# tests/*.rs is a module of the crate's one test binary (tests/main.rs), so a filter.
			if [[ $f == crates/$dir/tests/*/*.rs ]]; then
				f=${f#crates/"$dir"/tests/}
				targets+=("${f%%/*}::")
			elif [[ $f == crates/$dir/tests/* ]]; then
				f=${f##*/}
				targets+=("${f%.rs}::")
			fi
		done
		orch_run cargo test -q -p "$dir" --test tests -- --nocapture "${targets[@]}" >".spike/prep-data-$dir.log" 2>&1 || {
			echo "prep: DATA TEST FAIL $dir in $name"
			grep -E "panicked|FAILED|^error" ".spike/prep-data-$dir.log" | head -8
			exit 4
		}
		if grep -vE '^GX_ORACLE_REQUIRE( is set |=1 )' ".spike/prep-data-$dir.log" | grep -qE "$skip_re"; then
			echo "prep: DATA TEST SKIPPED $dir in $name (release absent)"
			grep -vE '^GX_ORACLE_REQUIRE( is set |=1 )' ".spike/prep-data-$dir.log" | grep -E "$skip_re" | head -5
			exit 4
		fi
	done
fi
if [ "$gate" = 1 ] && [ -x tools/gate.sh ]; then
	orch_run tools/gate.sh >.spike/prep-gate.log 2>&1 || {
		echo "prep: GATE FAIL in $name: $(tail -1 .spike/prep-gate.log)"
		grep -E "rc=[1-9]|NEW|stale" .spike/prep-gate.log | head -15
		exit 5
	}
fi
# A gate step may regenerate a tracked file (a lock file): left unstaged it stops the next rebase.
if [ -n "$(git status --short --untracked-files=no)" ]; then
	echo "prep: GATE REWROTE FILES in $name (amend them, then run prep again)"
	git status --short --untracked-files=no
	exit 6
fi
echo "prep: OK $name $(git log --oneline -1 | cut -c1-60)"
