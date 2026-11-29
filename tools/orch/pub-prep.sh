#!/usr/bin/env bash
# pub-prep.sh: start a publish round (or close one) for the docs-publish skill.
#
#   tools/orch/pub-prep.sh [--since ISO_TIME] [--name NAME] [--limit N]
#   tools/orch/pub-prep.sh --done
#   tools/orch/pub-prep.sh --help
#
# Start: makes a fresh worktree NAME (default pub-HHMM, UTC) on $ORCH_BASE, runs the setup hook in
# it, and writes under $ORCH_STATE/pub/:
#   merged.txt  pull requests merged after the last round: number, merge time, title (tab-separated)
#   commit      the base's short commit, which the round's numbers are tagged with
#   next        this round's start time, which becomes `last` when the round lands
# The last round's time is read from pub/last; with no such file, --since is required.
# Prints the worktree's name on its last line.
# --done: the round merged; move pub/next to pub/last.
# Exit status: 0 done; 2 usage or environment. Settings: tools/orch/lib.sh.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/orch/lib.sh
. "$HERE/lib.sh"

since="" name="" limit=100 done=0
while [ $# -gt 0 ]; do
	case "$1" in
	-h | --help) orch_help "$0"; exit 0 ;;
	--done) done=1; shift ;;
	--since | --name | --limit)
		[ $# -ge 2 ] || { echo "pub-prep: $1 needs a value" >&2; exit 2; }
		case "$1" in --since) since=$2 ;; --name) name=$2 ;; --limit) limit=$2 ;; esac
		shift 2
		;;
	*) echo "pub-prep: unknown argument $1 (see --help)" >&2; exit 2 ;;
	esac
done
[[ $limit =~ ^[0-9]+$ ]] || { echo "pub-prep: --limit takes a number" >&2; exit 2; }
orch_init || exit 2
pub=$ORCH_STATE/pub
mkdir -p "$pub"

if [ "$done" = 1 ]; then
	[ -f "$pub/next" ] || { echo "pub-prep: no round open ($pub/next missing)" >&2; exit 2; }
	mv "$pub/next" "$pub/last"
	echo "pub-prep: closed; last round at $(cat "$pub/last")"
	exit 0
fi
[ -n "$since" ] || since=$(cat "$pub/last" 2>/dev/null || true)
[ -n "$since" ] || { echo "pub-prep: no $pub/last yet; give --since ISO_TIME" >&2; exit 2; }
orch_repo || exit 2
name=${name:-pub-$(date -u +%H%M)}
[ ! -e "$ORCH_WORKTREES/$name" ] || { echo "pub-prep: $ORCH_WORKTREES/$name exists" >&2; exit 2; }

git -C "$ORCH_ROOT" fetch -q "$ORCH_REMOTE"
git -C "$ORCH_ROOT" worktree add -q -b "$name" "$ORCH_WORKTREES/$name" "$ORCH_BASE"
mkdir -p "$ORCH_WORKTREES/$name/.spike"
setup=${ORCH_SETUP:-tools/cards/fetch.sh}
if [ "$setup" != none ] && [ -x "$ORCH_WORKTREES/$name/$setup" ]; then
	(cd "$ORCH_WORKTREES/$name" && "./$setup" >.spike/pub-setup.log 2>&1) || echo "pub-prep: setup failed; see $name/.spike/pub-setup.log"
fi
gh pr list --repo "$ORCH_GH_REPO" --state merged --limit "$limit" --json number,mergedAt,title \
	--jq ".[]|select(.mergedAt>\"$since\")|[.number,.mergedAt,.title]|@tsv" | sort -n >"$pub/merged.txt"
git -C "$ORCH_ROOT" rev-parse --short "$ORCH_BASE" >"$pub/commit"
date -u +%Y-%m-%dT%H:%M:%SZ >"$pub/next"
echo "pub-prep: $(wc -l <"$pub/merged.txt") merged since $since; commit $(cat "$pub/commit")"
echo "$name"
