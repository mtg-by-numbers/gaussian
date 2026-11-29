#!/usr/bin/env bash
# train.sh: land finished worktrees one after another; a failed item is skipped and reported.
#
#   tools/orch/train.sh [--stop-on-fail] NAME:MESSAGE ...
#   tools/orch/train.sh --help
#
#   NAME     a worktree under $ORCH_WORKTREES whose branch is NAME, with its pull-request body
#            written at $ORCH_STATE/pr/NAME.md
#   MESSAGE  the commit message for its uncommitted work; empty (`NAME:`) commits nothing
#
# For each item, in order: prep.sh onto $ORCH_BASE (commit, rebase, tests, gate; with --onto the
# sha in $ORCH_STATE/bases/NAME when that file exists, for a branch built on an unmerged one),
# push, open the pull request (title = the commit subject, body = the PR file) or reuse an open
# one, queue auto-merge ($ORCH_MERGE), then land.sh until it merges; a merged item's worktree is
# then reaped (reap.sh). Run ONE train at a time. trainp.sh is the pipelined variant.
#
# A failed item (prep, push, no pull request, not merged) is reported, its log named, and skipped;
# the rest still land. --stop-on-fail stops at the first failure instead.
# The last line is `train: done; landed: A B; failed: C(prep) D(merge)` (or `failed: none`).
# Exit status: 0 none failed; 1 some failed; 2 usage or environment.
# Logs: $ORCH_STATE/logs/{prep,land}-NAME.log. Test seams: ORCH_PREP, ORCH_LAND and ORCH_REAP name
# the prep, land and reap scripts (default: this directory's). Settings: tools/orch/lib.sh.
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
[ $# -ge 1 ] || { echo "usage: train.sh [--stop-on-fail] NAME:MESSAGE ..." >&2; exit 2; }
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

failure() { # failure NAME WHY TEXT: report, remember, maybe stop
	echo "train: FAIL $1 ($2): $3"
	failed="$failed $1($2)"
	if [ "$stop" = 1 ]; then
		echo "train: done; landed:${landed:- none}; failed:$failed"
		exit 1
	fi
}

for item in "$@"; do
	n=${item%%:*} msg=${item#*:}
	[ -f "$ORCH_STATE/pr/$n.md" ] || { failure "$n" body "no $ORCH_STATE/pr/$n.md"; continue; }
	args=()
	[ -f "$ORCH_STATE/bases/$n" ] && args=(--onto "$(cat "$ORCH_STATE/bases/$n")")
	if ! "$prep" "${args[@]+"${args[@]}"}" "$n" "$ORCH_BASE" "$msg" >"$logs/prep-$n.log" 2>&1; then
		failure "$n" prep "$(tail -3 "$logs/prep-$n.log" | tr '\n' ' ')"
		continue
	fi
	rm -f "$ORCH_STATE/bases/$n"
	wt=$ORCH_WORKTREES/$n
	git -C "$wt" push -q --force-with-lease -u "$ORCH_REMOTE" "$n" || { failure "$n" push "git push refused"; continue; }
	pr=$(gh pr list --repo "$ORCH_GH_REPO" --head "$n" --state open --json number --jq '.[0].number // empty')
	if [ -z "$pr" ]; then
		title=$(git -C "$wt" log -1 --format=%s | cut -c1-240)
		pr=$(gh pr create --repo "$ORCH_GH_REPO" --head "$n" --base "$branch" --title "$title" \
			--body-file "$ORCH_STATE/pr/$n.md" | grep -o '[0-9]*$')
	fi
	[ -n "$pr" ] || { failure "$n" pr "no pull request"; continue; }
	gh pr merge "$pr" --repo "$ORCH_GH_REPO" --auto "--$ORCH_MERGE" >/dev/null || { failure "$n" queue "auto-merge refused for #$pr"; continue; }
	echo "train: queued #$pr $n"
	"$land" "$pr:$n" >"$logs/land-$n.log" 2>&1
	st=$(gh pr view "$pr" --repo "$ORCH_GH_REPO" --json state --jq .state)
	[ "$st" = MERGED ] || { failure "$n" merge "#$pr $st: $(tail -2 "$logs/land-$n.log" | tr '\n' ' ')"; continue; }
	echo "train: merged #$pr $n"
	landed="$landed $n"
	"$reap" "$n" 2>&1 | tail -1
done
echo "train: done; landed:${landed:- none}; failed:${failed:- none}"
[ -z "$failed" ]
