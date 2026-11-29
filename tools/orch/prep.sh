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
# Tests: `cargo test --workspace --no-fail-fast` when Cargo.toml exists. Gate: tools/gate.sh.
# Settings: tools/orch/lib.sh (ORCH_WORKTREES, ORCH_BASE, ORCH_RUN, ORCH_SETUP, ORCH_GIT_*).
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
	orch_run cargo test --workspace --no-fail-fast >.spike/prep-test.log 2>&1 || {
		echo "prep: TEST FAIL in $name"
		grep -E "panicked at|^error|test .* FAILED|left:|right:|-->" .spike/prep-test.log | head -25
		exit 4
	}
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
