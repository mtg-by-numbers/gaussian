# shellcheck shell=bash
# lib.sh: settings shared by the tools/orch scripts. Sourced, never run.
#
# Every setting is an environment variable with a default found by discovery, so nothing
# names one machine, user, home directory, repository owner or directory layout:
#
#   ORCH_ROOT        the main checkout (default: the directory holding the shared git dir)
#   ORCH_WORKTREES   where worktrees live, one per change (default: $ORCH_ROOT/.worktrees)
#   ORCH_STATE       the orchestrator's untracked files: pr/, bases/, logs/, pub/ (default: $ORCH_ROOT/.spike)
#   ORCH_REMOTE      the remote to fetch and push (default: origin)
#   ORCH_BASE        what a change rebases onto (default: $ORCH_REMOTE/main)
#   ORCH_GH_REPO     OWNER/NAME for gh (default: asked of gh in $ORCH_ROOT, only when a script needs it)
#   ORCH_CHECK       the required check's name on a pull request (default: gate)
#   ORCH_MERGE       the merge method for auto-merge: squash, merge or rebase (default: squash)
#   ORCH_RUN         optional wrapper every build and test runs under (e.g. tools/orch/run-low.sh)
#   ORCH_SETUP       a script run in a worktree before its tests (default: tools/cards/fetch.sh when
#                    present; `none` skips it)
#   ORCH_GIT_NAME, ORCH_GIT_EMAIL   optional commit identity; unset, git's own config is used
#   ORCH_POLL, ORCH_TRIES           seconds between polls and the number of polls (default 20, 360)

orch_init() {
	if [ -z "${ORCH_ROOT:-}" ]; then
		local common
		common=$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null) || {
			echo "orch: not inside a git checkout; set ORCH_ROOT" >&2
			return 2
		}
		ORCH_ROOT=$(dirname "$common")
	fi
	ORCH_WORKTREES=${ORCH_WORKTREES:-$ORCH_ROOT/.worktrees}
	ORCH_STATE=${ORCH_STATE:-$ORCH_ROOT/.spike}
	ORCH_REMOTE=${ORCH_REMOTE:-origin}
	ORCH_BASE=${ORCH_BASE:-$ORCH_REMOTE/main}
	ORCH_CHECK=${ORCH_CHECK:-gate}
	ORCH_MERGE=${ORCH_MERGE:-squash}
	ORCH_POLL=${ORCH_POLL:-20}
	ORCH_TRIES=${ORCH_TRIES:-360}
	export ORCH_ROOT ORCH_WORKTREES ORCH_STATE ORCH_REMOTE ORCH_BASE ORCH_CHECK ORCH_MERGE ORCH_POLL ORCH_TRIES
}

# orch_repo: sets ORCH_GH_REPO, asking gh when unset.
orch_repo() {
	if [ -z "${ORCH_GH_REPO:-}" ]; then
		ORCH_GH_REPO=$(cd "$ORCH_ROOT" && gh repo view --json nameWithOwner --jq .nameWithOwner) || {
			echo "orch: cannot discover the repository; set ORCH_GH_REPO=OWNER/NAME" >&2
			return 2
		}
	fi
	export ORCH_GH_REPO
}

# orch_git ARGS...: git with the configured identity, when one is set.
orch_git() {
	if [ -n "${ORCH_GIT_NAME:-}" ] && [ -n "${ORCH_GIT_EMAIL:-}" ]; then
		git -c user.name="$ORCH_GIT_NAME" -c user.email="$ORCH_GIT_EMAIL" "$@"
	else
		git "$@"
	fi
}

# orch_run CMD...: CMD under the ORCH_RUN wrapper when one is set.
orch_run() {
	if [ -n "${ORCH_RUN:-}" ]; then
		"$ORCH_RUN" "$@"
	else
		"$@"
	fi
}

# orch_help FILE: print FILE's leading comment block (the usage header) without the `# `.
orch_help() {
	sed -n '2,/^[^#]/{/^#/s/^# \{0,1\}//p}' "$1"
}

# orch_branch BASE: the branch name of a remote-tracking BASE (origin/main -> main).
orch_branch() {
	printf '%s\n' "${1#"$ORCH_REMOTE"/}"
}
