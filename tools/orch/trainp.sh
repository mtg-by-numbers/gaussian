#!/usr/bin/env bash
# trainp.sh: train.sh, pipelined: item k+1 is prepared while item k waits on its CI gate.
#
#   tools/orch/trainp.sh [--stop-on-fail] NAME:MESSAGE ...
#   tools/orch/trainp.sh --help
#
# Items are as in train.sh (a worktree NAME with its pull-request body at $ORCH_STATE/pr/NAME.md;
# an empty MESSAGE commits nothing). While item k is queued and waiting, item k+1 is prepared
# (commit, rebase, tests, gate) on top of k's branch. When k has merged:
#   - main's tree equals the tree k had when k+1 was stacked on it: k+1 is moved onto main and
#     pushed at once; the gate result stands, no second prep;
#   - otherwise (main moved, k did not merge, or the speculative prep failed): k+1 is taken off
#     k's commits and prepared in full on $ORCH_BASE.
# A merged item's worktree is reaped (reap.sh). A failed item is reported and skipped; the rest
# continue (--stop-on-fail stops at the first failure). Run ONE train at a time, and use train.sh
# for a branch built on an unmerged one (bases/NAME is not read here).
# The last line is `train: done; landed: A B; failed: C(prep) D(merge)` (or `failed: none`).
# Exit status: 0 none failed; 1 some failed; 2 usage or environment.
# Logs: $ORCH_STATE/logs/{prep,land}-NAME.log. Test seams: ORCH_PREP, ORCH_LAND and ORCH_REAP
# name the scripts (default: this directory's). Settings: tools/orch/lib.sh.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/orch/lib.sh
. "$HERE/lib.sh"

stop=0
while [ $# -gt 0 ]; do
	case "$1" in
	-h | --help) orch_help "$0"; exit 0 ;;
	--stop-on-fail) stop=1; shift ;;
	-*) echo "train: unknown option $1 (see --help)" >&2; exit 2 ;;
	*) break ;;
	esac
done
[ $# -ge 1 ] || { echo "usage: trainp.sh [--stop-on-fail] NAME:MESSAGE ..." >&2; exit 2; }
for item in "$@"; do
	[[ $item == *:* ]] && [[ ${item%%:*} =~ ^[A-Za-z0-9._-]+$ ]] || { echo "train: bad item '$item' (want NAME:MESSAGE)" >&2; exit 2; }
done
orch_init || exit 2
orch_repo || exit 2
prep=${ORCH_PREP:-$HERE/prep.sh}
land=${ORCH_LAND:-$HERE/land.sh}
reap=${ORCH_REAP:-$HERE/reap.sh}
logs=$ORCH_STATE/logs
mkdir -p "$logs"
branch=$(orch_branch "$ORCH_BASE")
landed="" failed=""
prev="" prevpr="" # the item now in CI, and its pull request
prev_merged=0 pr=""

wt() { printf '%s\n' "$ORCH_WORKTREES/$1"; }
tree() { git -C "$1" rev-parse "${2:-HEAD}^{tree}" 2>/dev/null; }

finish() { # finish: the train is over for an item that failed; print the last line and leave
	echo "train: done; landed:${landed:- none}; failed:${failed:- none}"
	[ -z "$failed" ]
	exit $?
}

failure() { # failure NAME WHY TEXT
	echo "train: FAIL $1 ($2): $3"
	failed="$failed $1($2)"
}

reap_merged() { # reap_merged NAME: best effort; the worktree is done once its pull request merged
	"$reap" "$1" 2>&1 | tail -1
}

push_pr() { # push_pr NAME: push, open or reuse the pull request, queue it; sets pr
	local n=$1 dir title
	dir=$(wt "$n")
	git -C "$dir" push -q --force-with-lease -u "$ORCH_REMOTE" "$n" || { failure "$n" push "git push refused"; return 1; }
	pr=$(gh pr list --repo "$ORCH_GH_REPO" --head "$n" --state open --json number --jq '.[0].number // empty')
	if [ -z "$pr" ]; then
		title=$(git -C "$dir" log --reverse --format=%s "$ORCH_BASE..HEAD" | head -1 | cut -c1-240)
		pr=$(gh pr create --repo "$ORCH_GH_REPO" --head "$n" --base "$branch" --title "$title" \
			--body-file "$ORCH_STATE/pr/$n.md" | grep -o '[0-9]*$')
	fi
	[ -n "$pr" ] || { failure "$n" pr "no pull request"; return 1; }
	gh pr merge "$pr" --repo "$ORCH_GH_REPO" --auto "--$ORCH_MERGE" >/dev/null || { failure "$n" queue "auto-merge refused for #$pr"; return 1; }
	echo "train: queued #$pr $n"
}

finish_prev() { # finish_prev: wait for the item in CI; sets prev_merged; records landed or failed
	prev_merged=0
	[ -n "$prev" ] || return 0
	local st
	"$land" "$prevpr:$prev" >"$logs/land-$prev.log" 2>&1
	st=$(gh pr view "$prevpr" --repo "$ORCH_GH_REPO" --json state --jq .state)
	if [ "$st" = MERGED ]; then
		echo "train: merged #$prevpr $prev"
		prev_merged=1
		landed="$landed $prev"
	else
		failure "$prev" merge "#$prevpr $st: $(tail -2 "$logs/land-$prev.log" | tr '\n' ' ')"
	fi
}

prep_full() { # prep_full NAME MESSAGE: prepare on $ORCH_BASE; 0 ready
	if ! "$prep" "$1" "$ORCH_BASE" "$2" >"$logs/prep-$1.log" 2>&1; then
		failure "$1" prep "$(tail -3 "$logs/prep-$1.log" | tr '\n' ' ')"
		return 1
	fi
}

# After the previous item's CI: decide how NAME gets onto main.
#   rest_next NAME PREV PREVHEAD SPEC_OK SPEC_TREE
# 0 NAME is ready to push, 1 it failed (reported).
rest_next() {
	local n=$1 was=$2 washead=$3 spec_ok=$4 spec_tree=$5 dir
	dir=$(wt "$n")
	git -C "$ORCH_ROOT" fetch -q "$ORCH_REMOTE"
	if [ "$prev_merged" = 1 ] && [ -n "$spec_ok" ] \
		&& [ "$(tree "$ORCH_ROOT" "$ORCH_BASE")" = "$(tree "$ORCH_ROOT" "$washead")" ] \
		&& orch_git -C "$dir" rebase -q --onto "$ORCH_BASE" "$washead" >/dev/null 2>&1 \
		&& [ "$(tree "$dir")" = "$spec_tree" ]; then
		echo "train: $n tested on $was, tree unchanged on main: gate result stands"
		return 0
	fi
	git -C "$dir" rebase --abort >/dev/null 2>&1
	# Take n off the previous item's commits if it sits on them, then prepare in full on main.
	if git -C "$dir" merge-base --is-ancestor "$washead" HEAD 2>/dev/null; then
		if ! orch_git -C "$dir" rebase -q --onto "$ORCH_BASE" "$washead" >/dev/null 2>&1; then
			git -C "$dir" rebase --abort >/dev/null 2>&1
			failure "$n" prep "cannot move off $was onto main (conflict)"
			return 1
		fi
	fi
	prep_full "$n" ""
}

for item in "$@"; do
	n=${item%%:*} msg=${item#*:}
	if [ ! -f "$ORCH_STATE/pr/$n.md" ]; then
		failure "$n" body "no $ORCH_STATE/pr/$n.md"
		[ "$stop" = 1 ] && { finish_prev; finish; }
		continue
	fi
	ok=1
	if [ -n "$prev" ]; then
		# Speculative: prepare n on top of prev's branch while prev's gate runs.
		was=$prev washead=$(git -C "$(wt "$prev")" rev-parse HEAD)
		spec_ok="" spec_tree=""
		if "$prep" "$n" "$prev" "$msg" >"$logs/prep-$n.log" 2>&1; then
			spec_ok=1
			spec_tree=$(tree "$(wt "$n")")
		fi
		git -C "$(wt "$n")" rebase --abort >/dev/null 2>&1
		finish_prev
		prev=""
		[ "$stop" = 1 ] && [ -n "$failed" ] && finish
		rest_next "$n" "$was" "$washead" "$spec_ok" "$spec_tree" || ok=0
		[ "$prev_merged" = 1 ] && reap_merged "$was"
	else
		prep_full "$n" "$msg" || ok=0
	fi
	if [ "$ok" = 1 ] && push_pr "$n"; then
		prev=$n prevpr=$pr
	elif [ "$stop" = 1 ]; then
		finish_prev
		finish
	fi
done
finish_prev
[ "$prev_merged" = 1 ] && reap_merged "$prev"
finish
