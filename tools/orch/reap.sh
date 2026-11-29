#!/usr/bin/env bash
# reap.sh: remove worktrees whose pull request has merged, with their Bazel output base and local branch.
#
#   tools/orch/reap.sh [--dry] NAME ...
#   tools/orch/reap.sh [--dry] --sweep
#   tools/orch/reap.sh --help
#
#   NAME     a worktree under $ORCH_WORKTREES (an empty NAME is skipped)
#   --sweep  every worktree under $ORCH_WORKTREES; kept ones are not listed
#   --dry    say what would be removed; remove nothing
#
# A worktree is kept, with the reason printed, unless ALL hold: its branch is the head of a MERGED
# pull request and its HEAD is that pull request's head commit; it has no tracked or untracked
# change outside .spike/; no process has its working directory inside it (an idle Bazel server
# does not count: it is shut down first); it holds no real file under .cards (links are fine, so a
# worktree that downloaded card data of its own is kept). Never reaped: the worktree holding
# $ORCH_STATE (the orchestrator's own) and the names in $ORCH_KEEP (space separated).
# Removal: the Bazel output base (under $ORCH_BAZEL_ROOT), the worktree, then its local branch.
# The last line is `reap: removed N kept M freed G GB`.
# Exit status: 0 done; 2 usage or environment (including gh failing).
# Settings: tools/orch/lib.sh, plus ORCH_KEEP and ORCH_BAZEL_ROOT (default
# ${XDG_CACHE_HOME:-$HOME/.cache}/bazel/_bazel_$USER; a missing directory is skipped).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/orch/lib.sh
. "$HERE/lib.sh"

dry=0 sweep=0 names=()
for a in "$@"; do
	case $a in
	-h | --help) orch_help "$0"; exit 0 ;;
	--dry) dry=1 ;;
	--sweep) sweep=1 ;;
	-*) echo "reap: unknown option $a (see --help)" >&2; exit 2 ;;
	*) names+=("$a") ;;
	esac
done
[ "$sweep" = 1 ] || [ ${#names[@]} -ge 1 ] || { echo "usage: reap.sh [--dry] NAME ... | --sweep" >&2; exit 2; }
orch_init || exit 2
orch_repo || exit 2
bazel_root=${ORCH_BAZEL_ROOT:-${XDG_CACHE_HOME:-$HOME/.cache}/bazel/_bazel_${USER:-$(id -un)}}

merged=$(gh pr list --repo "$ORCH_GH_REPO" --state merged --limit 1000 --json headRefName,headRefOid \
	--jq '.[]|.headRefName+" "+.headRefOid') || { echo "reap: gh failed" >&2; exit 2; }
if [ "$sweep" = 1 ]; then
	names=()
	for d in "$ORCH_WORKTREES"/*/; do [ -d "$d" ] && { d=${d%/}; names+=("${d##*/}"); }; done
fi

# The orchestrator's own worktree: the one that holds the state directory.
own=""
state_dir=$(dirname "$ORCH_STATE")
[ "$(dirname "$state_dir")" = "$ORCH_WORKTREES" ] && own=$(basename "$state_dir")

# Working directories of every process. An idle Bazel server sits in its worktree and is shut
# down below, so it does not count as work.
busy=()
for p in /proc/[0-9]*; do
	case $(tr '\0' ' ' <"$p/cmdline" 2>/dev/null) in "bazel("*) continue ;; esac
	c=$(readlink "$p/cwd" 2>/dev/null) && [ -n "$c" ] && busy+=("$c")
done

in_use() { # in_use DIR: some process works inside DIR
	local c
	for c in "${busy[@]+"${busy[@]}"}"; do
		[[ $c == "$1" || $c == "$1"/* ]] && return 0
	done
	return 1
}

avail() { df --output=avail -k "$ORCH_ROOT" | tail -1 | tr -d ' '; }

removed=0 kept=0 before=$(avail)
for n in "${names[@]}"; do
	[ -n "$n" ] || continue
	d=$ORCH_WORKTREES/$n
	[ -d "$d" ] || continue
	[ "$n" = "$own" ] && continue
	case " ${ORCH_KEEP:-} " in *" $n "*) continue ;; esac
	why="" br="" head=""
	br=$(git -C "$d" symbolic-ref -q --short HEAD) || why="detached head"
	head=$(git -C "$d" rev-parse HEAD 2>/dev/null)
	if [ -z "$why" ] && ! grep -qxF "$br $head" <<<"$merged"; then
		why="no merged pull request with this head"
	fi
	if [ -z "$why" ] && git -C "$d" status --porcelain | grep -qv '^?? \.spike/'; then
		why="uncommitted changes"
	fi
	if [ -z "$why" ] && in_use "$d"; then why="a process is working in it"; fi
	if [ -z "$why" ] && [ -n "$(find "$d/.cards" -mindepth 1 -maxdepth 2 ! -type l ! -type d 2>/dev/null | head -1)" ]; then
		why="holds real card data under .cards"
	fi
	if [ -n "$why" ]; then
		[ "$sweep" = 1 ] || echo "reap: kept $n: $why"
		kept=$((kept + 1))
		continue
	fi
	if [ "$dry" = 1 ]; then
		echo "reap: would remove $n"
		removed=$((removed + 1))
		continue
	fi
	ob=$bazel_root/$(printf %s "$d" | md5sum | cut -d' ' -f1)
	if [ -d "$ob" ]; then
		[ -x "$d/.bin/bazelisk" ] && (cd "$d" && timeout 60 .bin/bazelisk shutdown >/dev/null 2>&1)
		chmod -R u+w "$ob" 2>/dev/null
		rm -rf "$ob"
	fi
	if git -C "$ORCH_ROOT" worktree remove --force "$d" && git -C "$ORCH_ROOT" branch -q -D "$br"; then
		echo "reap: removed $n"
		removed=$((removed + 1))
	else
		echo "reap: FAILED $n"
		kept=$((kept + 1))
	fi
done
after=$(avail)
echo "reap: removed $removed kept $kept freed $(((after - before) / 1048576)) GB"
