#!/usr/bin/env bash
# land.sh: wait until queued pull requests merge, keeping each one mergeable meanwhile.
#
#   tools/orch/land.sh PR:WORKTREE ...
#   tools/orch/land.sh --help
#
#   PR        an open pull request number whose `pr` check is running or green
#   WORKTREE  the name of its worktree under $ORCH_WORKTREES (not a path)
#
# This script does not merge: the sweeper (opsd) merges a non-draft pull request once its own `pr`
# check is green (docs/hld/23-merge-queue.md); there is no merge queue and no auto-merge. It polls
# every $ORCH_POLL seconds, up to $ORCH_TRIES times, until each pull request is merged. A BEHIND
# pull request is rebased onto $ORCH_BASE and force-pushed (with lease). It reads the
# $ORCH_CHECK check of the pull request's CURRENT head commit only, so an older push never counts.
#
# Exit status: 0 all merged; 1 a check failed, a rebase conflicted (aborted, nothing pushed), the
# pull request is DIRTY against main (resolve by hand or hand it back to its author), or timeout;
# 2 usage or environment. Settings: tools/orch/lib.sh (ORCH_GH_REPO, ORCH_CHECK, ORCH_POLL, ...).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/orch/lib.sh
. "$HERE/lib.sh"

case "${1:-}" in
-h | --help) orch_help "$0"; exit 0 ;;
"") echo "usage: land.sh PR:WORKTREE ..." >&2; exit 2 ;;
esac
for item in "$@"; do
	[[ $item =~ ^[0-9]+:[A-Za-z0-9._/-]+$ ]] || { echo "land: bad item '$item' (want PR:WORKTREE)" >&2; exit 2; }
done
orch_init || exit 2
orch_repo || exit 2

rebase() { # rebase PR WORKTREE: onto ORCH_BASE, push
	local wt=$ORCH_WORKTREES/$2
	git -C "$wt" fetch -q "$ORCH_REMOTE"
	if orch_git -C "$wt" rebase -q "$ORCH_BASE"; then
		git -C "$wt" push -q --force-with-lease "$ORCH_REMOTE" HEAD && echo "land: rebased #$1"
	else
		git -C "$wt" rebase --abort
		echo "land: CONFLICT rebasing #$1 onto $ORCH_BASE"
		exit 1
	fi
}

todo=("$@")
for _ in $(seq 1 "$ORCH_TRIES"); do
	[ ${#todo[@]} -eq 0 ] && { echo "land: all landed"; exit 0; }
	rest=()
	for item in "${todo[@]}"; do
		pr=${item%%:*}
		read -r state mss sha < <(gh pr view "$pr" --repo "$ORCH_GH_REPO" --json state,mergeStateStatus,headRefOid \
			--jq '.state+" "+.mergeStateStatus+" "+.headRefOid')
		case "${state:-}" in
		MERGED) echo "land: merged #$pr"; continue ;;
		CLOSED) echo "land: #$pr was CLOSED"; exit 1 ;;
		esac
		rest+=("$item")
		check=$(gh api "repos/$ORCH_GH_REPO/commits/$sha/check-runs" \
			--jq "[.check_runs[]|select(.name==\"$ORCH_CHECK\")|.conclusion // \"pending\"]|first // \"none\"")
		case "$check" in
		failure | cancelled | timed_out) echo "land: FAIL #$pr: $ORCH_CHECK $check at $sha"; exit 1 ;;
		esac
		case "$mss" in
		DIRTY) echo "land: CONFLICT #$pr is DIRTY against main: resolve by hand"; exit 1 ;;
		BEHIND) rebase "$pr" "${item#*:}" ;;
		esac
	done
	todo=("${rest[@]+"${rest[@]}"}")
	[ ${#todo[@]} -eq 0 ] && { echo "land: all landed"; exit 0; }
	sleep "$ORCH_POLL"
done
echo "land: timeout waiting for ${todo[*]}"
exit 1
