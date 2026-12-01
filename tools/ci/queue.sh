#!/usr/bin/env bash
# queue.sh: put pull requests on the merge queue, take them off, hold and release the queue,
# and print (or, with --apply, run) the cutover to batches and the rollback to the native queue.
#
#   tools/ci/queue.sh status
#   tools/ci/queue.sh add N...         label pull requests for the queue, refusing those not ready
#   tools/ci/queue.sh remove N...      take the label off
#   tools/ci/queue.sh hold "why"       record the queued pull requests in order, take them out
#   tools/ci/queue.sh release          put the recorded ones back, in the recorded order
#   tools/ci/queue.sh cutover [--apply]    native queue -> batches; prints the steps, runs none without --apply
#   tools/ci/queue.sh rollback [--apply]   batches -> native queue; the reverse
#   tools/ci/queue.sh --help
#
# status is read-only. add refuses a draft, a pull request that is not open, one whose `pr`
# check is not success, and one that changes a protected path (a prefix or file named in
# .github/CODEOWNERS, or .mergify.yml) without the label owner-ok. It prints one line per pull
# request, `queued #N` or `refused #N: why`, and exits 1 when any was refused. status also prints
# whether the ruleset restricts updates of the branch and who may bypass.
#
# Entry is by the queue app's comment command: after its refusals pass, add puts the label and
# then posts the comment `@mergifyio queue` on the pull request. When the newest comment by the
# current user is already that command and the label is already on, add does nothing and prints
# `queued #N (already)`. remove takes the label off, and the app takes the pull request out of
# the queue when the label goes. release enters the recorded pull requests through the same path
# (label, then comment).
#
# hold writes the state file (a reason line, then one `number<TAB>time` line per pull request, in
# the order the label was added) and then removes the label; it refuses when the file exists.
# release labels the recorded pull requests one second apart (GX_RELEASE_GAP), skips and names
# any that is closed, merged or draft by then, and deletes the file.
#
# hold and release follow the engine. The paragraph above is the batch engine. While QUEUE_ENGINE is
# not batch (unset means native), hold first sets the repository variable GX_QUEUE_HOLD to the reason:
# the auto-rebase job re-arms nothing and labels no removal while it is set, and the pins workflow
# pushes its branch but does not arm its pull request. hold then writes the state file (the reason
# line, `engine<TAB>native`, then one `number<TAB>queue:POSITION` line per native queue entry in
# position order, then one `number<TAB>auto` line per other open non-draft pull request with
# auto-merge on), takes each out of the queue and turns its auto-merge off, and checks both. It
# refuses when the file exists or the variable is already set. release follows the engine the file
# records: for a native hold it gives each recorded pull request auto-merge again through GraphQL
# `enablePullRequestAutoMerge` with no merge method (the queue sets it), or queues it at once when
# auto-merge is refused because its checks are already green, GX_RELEASE_GAP apart. It skips and
# names any that is closed, merged, draft or labelled needs-owner (GX_HOLD_LABEL), then unsets
# GX_QUEUE_HOLD and deletes the file. When a step fails the variable and the file are kept, and a
# second release passes over what is already armed or queued. A pull request that someone arms by
# hand during a hold is not stopped; status shows the variable.
#
# add also refuses, while QUEUE_ENGINE is not batch (unset means native), a pull request whose base
# is the default branch: `refused #N: the batch queue is not live on BRANCH (QUEUE_ENGINE is native)`.
# A pull request to another base (the lab branch) is not subject to this.
#
# cutover and rollback are settings only (a variable, a ruleset, labels, auto-merge); neither has
# a pull-request step. The queue configuration must already name the default branch as its base
# before cutover (step 1 checks it). Rollback leaves the configuration as it is: with no labelled
# pull request and the native rule back, it does nothing.
#
# cutover and rollback print each step with the check that follows it, and change nothing
# unless --apply is given. With --apply each step runs, then its check; the first step or check
# that fails stops the tool with the remaining steps printed. They are the owner's to run.
#
# The two rulesets (ops/queue/ruleset-native.json, ops/queue/ruleset-batch.json) are PUT bodies
# for the ruleset on the default branch and cannot carry comments (the API rejects unknown
# keys), so they are described here:
#   - ruleset-native.json restores today's rules: the merge_queue rule and the required status
#     `gate`, no bypass actors.
#   - ruleset-batch.json has no merge_queue rule. Its required status is `pr` (the app adds the base
#     branch's required status to its own conditions, and `gate` is a batch's status, which the
#     pull request itself never has), and a second rule, `update`, restricts updates of the branch
#     to bypass actors. The queue app (app id 10562) is the one bypass actor, so only it can move
#     the branch; a hand merge is refused.
#
# Settings (environment variables, each with a discovered default):
#   GX_REPO          OWNER/NAME (default: the origin remote's)
#   GX_QUEUE_LABEL   the queue label (default: queue)
#   GX_QUEUE_COMMAND the comment that queues a pull request (default: @mergifyio queue)
#   GX_QUEUE_STATE   the hold's state file, never in the repository (default: $HOME/.config/gaussian/queue-hold.tsv)
#   GX_RULESET_ID    the ruleset to edit (default: the one targeting the default branch that
#                    carries a required_status_checks rule)
#   GX_CODEOWNERS    the protected paths file (default: .github/CODEOWNERS of this checkout)
#   GX_OWNER_LABEL   the label that clears a protected path (default: owner-ok)
#   GX_PR_CHECK      the pull request check add requires (default: pr)
#   GX_BRANCH        the default branch (default: main)
#   GX_RELEASE_GAP   seconds between the pull requests release puts back (default: 1)
#   GX_QUEUE_ENGINE  the engine hold acts for (default: the repository variable QUEUE_ENGINE)
#   GX_HOLD_LABEL    the label a native release never re-arms (default: needs-owner)
#
# Exit status: 0 done; 1 refused or a step failed; 2 usage or environment.
set -u
SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
ROOT=$(cd "$(dirname "$0")/../.." && pwd)

usage() { sed -n '2,/^[^#]/{/^#/s/^# \{0,1\}//p}' "$SELF"; }
die() { echo "queue: $*" >&2; exit 2; }
# ghq: gh that never reads the caller's stdin, so it is safe inside a while-read loop.
ghq() { gh "$@" </dev/null; }

init() {
	if [ -z "${GX_REPO:-}" ]; then
		local url
		url=$(git -C "$ROOT" remote get-url origin 2>/dev/null) || url=""
		GX_REPO=$(printf '%s\n' "$url" | sed -E 's#^.*[:/]([^/:]+/[^/]+)$#\1#; s#\.git$##')
		case "$GX_REPO" in */*) ;; *) die "cannot discover the repository; set GX_REPO=OWNER/NAME" ;; esac
	fi
	GX_QUEUE_LABEL=${GX_QUEUE_LABEL:-queue}
	GX_QUEUE_COMMAND=${GX_QUEUE_COMMAND:-@mergifyio queue}
	GX_QUEUE_STATE=${GX_QUEUE_STATE:-$HOME/.config/gaussian/queue-hold.tsv}
	GX_CODEOWNERS=${GX_CODEOWNERS:-$ROOT/.github/CODEOWNERS}
	GX_OWNER_LABEL=${GX_OWNER_LABEL:-owner-ok}
	GX_PR_CHECK=${GX_PR_CHECK:-pr}
	GX_BRANCH=${GX_BRANCH:-main}
	GX_RELEASE_GAP=${GX_RELEASE_GAP:-1}
	GX_HOLD_LABEL=${GX_HOLD_LABEL:-needs-owner}
	export GX_REPO GX_QUEUE_COMMAND GX_QUEUE_LABEL GX_QUEUE_STATE GX_CODEOWNERS GX_OWNER_LABEL GX_PR_CHECK GX_BRANCH GX_RELEASE_GAP
}

# ruleset_id: sets GX_RULESET_ID, finding the ruleset on the default branch with a required status.
ruleset_id() {
	if [ -z "${GX_RULESET_ID:-}" ]; then
		local id
		while read -r id; do
			[ -n "$id" ] || continue
			GX_RULESET_ID=$(ghq api "repos/$GX_REPO/rulesets/$id" --jq \
				'select(.target=="branch" and ((.conditions.ref_name.include // [])|index("~DEFAULT_BRANCH")!=null) and ([.rules[].type]|index("required_status_checks")!=null))|.id') || GX_RULESET_ID=""
			[ -n "$GX_RULESET_ID" ] && break
		done < <(ghq api "repos/$GX_REPO/rulesets" --jq '.[]|select(.target=="branch")|.id')
		[ -n "${GX_RULESET_ID:-}" ] || die "no ruleset on the default branch carries required_status_checks; set GX_RULESET_ID"
	fi
	export GX_RULESET_ID
}

# var_get NAME: prints a repository variable's value, or nothing when it is unset. The REST path
# works on every gh; `gh variable get` is missing from older ones.
var_get() {
	local v
	v=$(ghq api "repos/$GX_REPO/actions/variables/$1" --jq .value 2>/dev/null) || v=""
	printf '%s\n' "$v"
}

# engine: prints batch or native; GX_QUEUE_ENGINE overrides the repository variable.
engine() {
	local e=${GX_QUEUE_ENGINE:-}
	[ -n "$e" ] || e=$(var_get QUEUE_ENGINE)
	if [ "$e" = batch ]; then echo batch; else echo native; fi
}

ruleset_jq() { ghq api "repos/$GX_REPO/rulesets/$GX_RULESET_ID" --jq "$1"; }

has_merge_queue() { # prints true or false
	ghq api "repos/$GX_REPO/rulesets/$GX_RULESET_ID" --jq '[.rules[].type]|index("merge_queue")!=null'
}

check_numbers() {
	local n
	[ $# -gt 0 ] || die "usage: queue.sh VERB N..."
	for n in "$@"; do [[ $n =~ ^[0-9]+$ ]] || die "bad pull request number '$n'"; done
}

# Labels and the queue command go through the REST API: `gh pr edit` and `gh pr comment` also read
# the retired classic-projects field of a pull request and fail on this repository.
label_add() { ghq api -X POST "repos/$GX_REPO/issues/$1/labels" -f "labels[]=$GX_QUEUE_LABEL" >/dev/null; }
# Removing a label that is not there is a 404 from the API: success, as `gh pr edit --remove-label` was.
label_remove() {
	ghq api -X DELETE "repos/$GX_REPO/issues/$1/labels/$GX_QUEUE_LABEL" >/dev/null 2>&1 && return 0
	! ghq api "repos/$GX_REPO/issues/$1/labels" --jq '.[].name' | grep -qx "$GX_QUEUE_LABEL"
}
queue_comment() { ghq api -X POST "repos/$GX_REPO/issues/$1/comments" -f "body=$GX_QUEUE_COMMAND" >/dev/null; }

# queued: the labelled open pull requests, "number<TAB>time", in order of labelling.
queued() {
	local n when
	while read -r n; do
		[ -n "$n" ] || continue
		when=$(ghq api "repos/$GX_REPO/issues/$n/events" --paginate --jq \
			".[]|select(.event==\"labeled\" and .label.name==\"$GX_QUEUE_LABEL\")|.created_at" | tail -n 1)
		printf '%s\t%s\n' "${when:-0}" "$n"
	done < <(ghq pr list --repo "$GX_REPO" --label "$GX_QUEUE_LABEL" --state open --limit 200 --json number --jq '.[].number') |
		sort -t$'\t' -k1,1 -k2,2n | awk -F'\t' '{print $2 "\t" $1}'
}

pr_state() { # prints "STATE isDraft"
	ghq pr view "$1" --repo "$GX_REPO" --json state,isDraft --jq '.state+" "+(.isDraft|tostring)'
}

protected_patterns() {
	[ -r "$GX_CODEOWNERS" ] || die "cannot read $GX_CODEOWNERS"
	awk '!/^[[:space:]]*(#|$)/ {print $1}' "$GX_CODEOWNERS"
	echo ".mergify.yml"
}

# protected_hit FILE...: prints the first file inside a protected path, else nothing.
protected_hit() {
	local pats p f
	pats=$(protected_patterns) || exit 2
	for f in "$@"; do
		while read -r p; do
			[ -n "$p" ] || continue
			p=${p#/}
			case "$p" in
			*/) [[ $f == "$p"* ]] && { echo "$f"; return 0; } ;;
			*) { [ "$f" = "$p" ] || [[ $f == "$p"/* ]]; } && { echo "$f"; return 0; } ;;
			esac
		done <<<"$pats"
	done
	return 0
}

# enter N: the label, then the queue command as a comment. Prints why and returns 1 on failure.
enter() {
	label_add "$1" || { echo "refused #$1: gh could not add the label"; return 1; }
	queue_comment "$1" || { echo "refused #$1: gh could not post the queue command"; return 1; }
}

# already_queued N: the label is on and the newest comment by the current user is the command.
already_queued() {
	local me newest
	ghq pr view "$1" --repo "$GX_REPO" --json labels --jq '.labels[].name' | grep -qx "$GX_QUEUE_LABEL" || return 1
	me=$(ghq api user --jq .login) || return 1
	newest=$(ghq pr view "$1" --repo "$GX_REPO" --json comments --jq \
		"[.comments[]|select(.author.login==\"$me\")|.body]|last // \"\"") || return 1
	[ "$newest" = "$GX_QUEUE_COMMAND" ]
}

# try_add N: prints one line; returns 1 when refused.
try_add() {
	local n=$1 st dr why="" base engine check labels files hit
	read -r st dr <<<"$(pr_state "$n")"
	if [ "${st:-}" != OPEN ]; then
		why="not open (${st:-unknown})"
	elif [ "$dr" = true ]; then
		why="draft"
	else
		base=$(ghq pr view "$n" --repo "$GX_REPO" --json baseRefName --jq .baseRefName)
		engine=$(var_get QUEUE_ENGINE)
		if [ "${engine:-native}" != batch ] && [ "$base" = "$GX_BRANCH" ]; then
			why="the batch queue is not live on $GX_BRANCH (QUEUE_ENGINE is ${engine:-native})"
		fi
	fi
	if [ -z "$why" ]; then
		check=$(ghq pr view "$n" --repo "$GX_REPO" --json statusCheckRollup --jq \
			"[.statusCheckRollup[]|select((.name // .context)==\"$GX_PR_CHECK\")|(.conclusion // .state)]|first // \"none\"")
		[ "$check" = SUCCESS ] || why="check $GX_PR_CHECK is ${check:-none}, not success"
	fi
	if [ -z "$why" ]; then
		mapfile -t files < <(ghq api "repos/$GX_REPO/pulls/$n/files" --paginate --jq '.[].filename')
		hit=$(protected_hit "${files[@]}")
		if [ -n "$hit" ]; then
			labels=$(ghq pr view "$n" --repo "$GX_REPO" --json labels --jq '.labels[].name')
			grep -qx "$GX_OWNER_LABEL" <<<"$labels" || why="changes protected path $hit without the label $GX_OWNER_LABEL"
		fi
	fi
	if [ -n "$why" ]; then
		echo "refused #$n: $why"
		return 1
	fi
	if already_queued "$n"; then
		echo "queued #$n (already)"
		return 0
	fi
	enter "$n" || return 1
	echo "queued #$n"
}

cmd_add() {
	local n rc=0
	check_numbers "$@"
	for n in "$@"; do try_add "$n" || rc=1; done
	return "$rc"
}

cmd_remove() {
	local n rc=0
	check_numbers "$@"
	for n in "$@"; do
		if label_remove "$n"; then echo "removed #$n"; else echo "failed #$n"; rc=1; fi
	done
	return "$rc"
}

# ---- the native queue: entries, one pull request's state, and the four mutations.

# GraphQL text: its $names are GraphQL variables, never the shell's.
# shellcheck disable=SC2016
{
	Q_ENTRIES='query($owner:String!,$name:String!,$branch:String!){repository(owner:$owner,name:$name){mergeQueue(branch:$branch){entries(first:100){nodes{position pullRequest{number}}}}}}'
	Q_PR='query($owner:String!,$name:String!,$n:Int!){repository(owner:$owner,name:$name){pullRequest(number:$n){id state isDraft isInMergeQueue autoMergeRequest{enabledAt} labels(first:100){nodes{name}}}}}'
	M_DEQUEUE='mutation($id:ID!){dequeuePullRequest(input:{id:$id}){clientMutationId}}'
	M_DISARM='mutation($id:ID!){disablePullRequestAutoMerge(input:{pullRequestId:$id}){clientMutationId}}'
	M_ARM='mutation($id:ID!){enablePullRequestAutoMerge(input:{pullRequestId:$id}){clientMutationId}}'
	M_ENQUEUE='mutation($id:ID!){enqueuePullRequest(input:{pullRequestId:$id}){clientMutationId}}'
}

# native_entries: the native queue's entries, "number<TAB>queue:POSITION", in position order.
native_entries() {
	ghq api graphql -f query="$Q_ENTRIES" -F owner="${GX_REPO%/*}" -F name="${GX_REPO#*/}" -F branch="$GX_BRANCH" --jq \
		'(.data.repository.mergeQueue.entries.nodes // [])|sort_by(.position)[]|"\(.pullRequest.number)\tqueue:\(.position)"'
}

# native_armed: the open non-draft pull requests with auto-merge on, one number a line, ascending.
native_armed() {
	ghq pr list --repo "$GX_REPO" --state open --limit 200 --json number,isDraft,autoMergeRequest --jq \
		'[.[]|select(.autoMergeRequest!=null and (.isDraft|not))|.number]|sort|.[]'
}

# native_pr N: prints "ID STATE isDraft isInMergeQueue hasAutoMerge LABEL,LABEL...".
native_pr() {
	ghq api graphql -f query="$Q_PR" -F owner="${GX_REPO%/*}" -F name="${GX_REPO#*/}" -F n="$1" --jq \
		'.data.repository.pullRequest|[.id,.state,(.isDraft|tostring),(.isInMergeQueue|tostring),((.autoMergeRequest!=null)|tostring),([.labels.nodes[].name]|join(","))]|join(" ")'
}

mutate() { ghq api graphql -f query="$1" -F id="$2" >/dev/null 2>&1; }

native_hold() { # native_hold REASON
	local reason=$1 held entries armed rows n how id st dr inq auto labels rc=0
	held=$(var_get GX_QUEUE_HOLD)
	if [ -n "$held" ]; then
		echo "queue: the queue is already held (GX_QUEUE_HOLD: $held) with no state file here; release it where it was held, or delete the variable" >&2
		return 1
	fi
	entries=$(native_entries) || { echo "queue: cannot read the native queue; nothing changed" >&2; return 1; }
	armed=$(native_armed) || { echo "queue: cannot list the pull requests; nothing changed" >&2; return 1; }
	rows=$entries
	for n in $armed; do
		grep -q "^$n	" <<<"$entries" || rows="${rows:+$rows$'\n'}$n	auto"
	done
	# The variable first: the removals below start the auto-rebase job, which must already see it.
	ghq variable set GX_QUEUE_HOLD --body "$reason" --repo "$GX_REPO" >/dev/null ||
		{ echo "queue: cannot set GX_QUEUE_HOLD; nothing changed" >&2; return 1; }
	mkdir -p "$(dirname "$GX_QUEUE_STATE")" || return 1
	{
		printf 'reason\t%s\n' "$reason"
		printf 'engine\tnative\n'
		[ -z "$rows" ] || printf '%s\n' "$rows"
	} >"$GX_QUEUE_STATE" || return 1
	while IFS=$'\t' read -r n how; do
		[ -n "$n" ] || continue
		read -r id st dr inq auto labels <<<"$(native_pr "$n")"
		if [ -z "${id:-}" ]; then echo "failed to read #$n"; rc=1; continue; fi
		# Out of the queue first, then auto-merge off; either may already be so, and the check decides.
		[ "$inq" != true ] || mutate "$M_DEQUEUE" "$id"
		mutate "$M_DISARM" "$id"
		read -r id st dr inq auto labels <<<"$(native_pr "$n")"
		if [ "${inq:-}" = false ] && [ "${auto:-}" = false ]; then
			echo "held #$n ($how)"
		else
			echo "failed to hold #$n: in the queue ${inq:-unknown}, auto-merge ${auto:-unknown}"
			rc=1
		fi
	done <<<"$rows"
	echo "hold: $reason ($GX_QUEUE_STATE, GX_QUEUE_HOLD set)"
	return "$rc"
}

native_release() {
	local n how id st dr inq auto labels first=1 rc=0
	while IFS=$'\t' read -r n how; do
		[[ $n =~ ^[0-9]+$ ]] || continue
		read -r id st dr inq auto labels <<<"$(native_pr "$n")"
		if [ -z "${id:-}" ]; then
			echo "failed to read #$n"
			rc=1
			continue
		elif [ "$st" != OPEN ]; then
			echo "skipped #$n: $st"
			continue
		elif [ "$dr" = true ]; then
			echo "skipped #$n: draft"
			continue
		elif grep -qx "$GX_HOLD_LABEL" <<<"${labels//,/$'\n'}"; then
			echo "skipped #$n: labelled $GX_HOLD_LABEL"
			continue
		elif [ "$inq" = true ] || [ "$auto" = true ]; then
			echo "released #$n (already)"
			continue
		fi
		[ "$first" = 1 ] || sleep "$GX_RELEASE_GAP"
		first=0
		# Auto-merge is refused when every check has passed: nothing to wait for, so queue it.
		if mutate "$M_ARM" "$id"; then
			echo "released #$n"
		elif mutate "$M_ENQUEUE" "$id"; then
			echo "released #$n (queued at once)"
		else
			echo "failed to re-arm #$n"
			rc=1
		fi
	done <"$GX_QUEUE_STATE"
	[ "$rc" = 0 ] || { echo "queue: some pull requests were not re-armed; the hold file and GX_QUEUE_HOLD are kept" >&2; return 1; }
	if ! ghq variable delete GX_QUEUE_HOLD --repo "$GX_REPO" >/dev/null 2>&1 && [ -n "$(var_get GX_QUEUE_HOLD)" ]; then
		echo "queue: cannot delete GX_QUEUE_HOLD; the hold file is kept" >&2
		return 1
	fi
	rm -f "$GX_QUEUE_STATE"
	echo "release: done (GX_QUEUE_HOLD unset)"
}

cmd_hold() {
	[ $# -ge 1 ] && [ -n "$1" ] || die 'usage: queue.sh hold "why"'
	if [ -e "$GX_QUEUE_STATE" ]; then
		echo "queue: a hold already exists ($GX_QUEUE_STATE); release it first" >&2
		return 1
	fi
	local reason=${*//[$'\t\n']/ } rows n rc=0
	if [ "$(engine)" = native ]; then
		native_hold "$reason"
		return
	fi
	rows=$(queued) || return 1
	mkdir -p "$(dirname "$GX_QUEUE_STATE")" || return 1
	{
		printf 'reason\t%s\n' "$reason"
		[ -z "$rows" ] || printf '%s\n' "$rows"
	} >"$GX_QUEUE_STATE" || return 1
	while IFS=$'\t' read -r n _; do
		[ -n "$n" ] || continue
		if label_remove "$n"; then echo "held #$n"; else echo "failed to unlabel #$n"; rc=1; fi
	done <<<"$rows"
	echo "hold: $reason ($GX_QUEUE_STATE)"
	return "$rc"
}

cmd_release() {
	[ -e "$GX_QUEUE_STATE" ] || { echo "queue: no hold ($GX_QUEUE_STATE)" >&2; return 1; }
	# The file says which engine held: a hold made under one engine is released the same way.
	if grep -q "^engine	native$" "$GX_QUEUE_STATE"; then
		native_release
		return
	fi
	local n st dr first=1 rc=0
	while IFS=$'\t' read -r n _; do
		{ [ -n "$n" ] && [ "$n" != reason ]; } || continue
		read -r st dr <<<"$(pr_state "$n")"
		if [ "${st:-}" != OPEN ]; then
			echo "skipped #$n: ${st:-unknown}"
			continue
		elif [ "$dr" = true ]; then
			echo "skipped #$n: draft"
			continue
		fi
		[ "$first" = 1 ] || sleep "$GX_RELEASE_GAP"
		first=0
		if enter "$n" >/dev/null; then echo "released #$n"; else echo "failed to relabel #$n"; rc=1; fi
	done <"$GX_QUEUE_STATE"
	[ "$rc" = 0 ] || { echo "queue: some labels failed; the hold file is kept" >&2; return 1; }
	rm -f "$GX_QUEUE_STATE"
	echo "release: done"
}

cmd_status() {
	local engine v n t key val
	engine=$(var_get QUEUE_ENGINE)
	echo "engine: ${engine:-native}"
	ruleset_id
	echo "ruleset: $GX_RULESET_ID, merge_queue rule: $(has_merge_queue)"
	echo "updates restricted: $(ruleset_jq '[.rules[].type]|index("update")!=null'), bypass: $(ruleset_jq '[.bypass_actors[]|.actor_type+" "+(.actor_id|tostring)+" ("+.bypass_mode+")"]|join(", ")' | sed 's/^$/none/')"
	echo "queued (in order of labelling):"
	local rows
	rows=$(queued)
	if [ -z "$rows" ]; then echo "  none"; else
		while IFS=$'\t' read -r n t; do echo "  #$n  labelled $t"; done <<<"$rows"
	fi
	if [ -e "$GX_QUEUE_STATE" ]; then
		echo "hold: $GX_QUEUE_STATE"
		while IFS=$'\t' read -r key val; do
			case "$key:$val" in
			reason:* | engine:*) echo "  $key: $val" ;;
			:*) ;;
			*:queue:* | *:auto) echo "  #$key  $val" ;;
			*) echo "  #$key  labelled $val" ;;
			esac
		done <"$GX_QUEUE_STATE"
	else
		echo "hold: none"
	fi
	for v in GX_QUEUE_HOLD GX_BATCH_RUNS_ON GX_PR_RUNS_ON GX_TEST_SHARDS GX_BENCH_SHARDS; do
		val=$(var_get "$v")
		echo "$v: ${val:-(unset)}"
	done
}

# ---- cutover and rollback: a list of steps, each a command and the check that follows it.

STEP_DESC=()
STEP_CMD=()
STEP_CHECK=()
step() { STEP_DESC+=("$1"); STEP_CMD+=("$2"); STEP_CHECK+=("$3"); }

# Commands are text with @Q@ standing for this tool; printed as tools/ci/queue.sh, run as $SELF.
show() { printf '%s' "${1//@Q@/tools/ci/queue.sh}"; }

print_steps() { # print_steps FROM
	local i
	for ((i = $1; i < ${#STEP_DESC[@]}; i++)); do
		echo "step $((i + 1)): ${STEP_DESC[$i]}"
		echo "  run:   $(show "${STEP_CMD[$i]}")"
		echo "  check: $(show "${STEP_CHECK[$i]}")"
	done
}

run_steps() { # run_steps: the first failure stops the tool and prints the rest
	local i cmd
	cd "$ROOT" || exit 2
	for ((i = 0; i < ${#STEP_DESC[@]}; i++)); do
		echo "step $((i + 1)): ${STEP_DESC[$i]}"
		echo "  run:   $(show "${STEP_CMD[$i]}")"
		cmd=${STEP_CMD[$i]//@Q@/\"\$SELF\"}
		if ! eval "$cmd"; then
			echo "queue: step $((i + 1)) FAILED; stopping. Remaining steps, not run:"
			print_steps $((i + 1))
			return 1
		fi
		cmd=${STEP_CHECK[$i]//@Q@/\"\$SELF\"}
		echo "  check: $(show "${STEP_CHECK[$i]}")"
		if ! eval "$cmd"; then
			echo "queue: check after step $((i + 1)) FAILED; stopping. Remaining steps, not run:"
			print_steps $((i + 1))
			return 1
		fi
		echo "  ok"
	done
}

# rs_check MQ UPDATE CONTEXT: text of a check that the ruleset has (or lacks) the merge_queue rule,
# has (or lacks) the update rule, and requires exactly that status context.
rs_check() {
	local api="gh api repos/$GX_REPO/rulesets/$GX_RULESET_ID --jq"
	printf '%s' "test \"\$($api '[.rules[].type]|index(\"merge_queue\")!=null')\" = $1" \
		" && test \"\$($api '[.rules[].type]|index(\"update\")!=null')\" = $2" \
		" && test \"\$($api '[.rules[]|select(.type==\"required_status_checks\")|.parameters.required_status_checks[].context]|join(\",\")')\" = $3"
}

plan_cutover() {
	local n nq cfg autos
	nq="test \"\$(gh api graphql -f query='{repository(owner:\"${GX_REPO%/*}\",name:\"${GX_REPO#*/}\"){mergeQueue(branch:\"$GX_BRANCH\"){entries{totalCount}}}}' --jq '.data.repository.mergeQueue.entries.totalCount // 0')\" = 0"
	cfg="gh api repos/$GX_REPO/contents/.mergify.yml -H 'Accept: application/vnd.github.raw' | grep -Eq \"base(=|~=)[^#]*\\b$GX_BRANCH\\b\""
	step "precondition, read-only: the native queue is empty; no hold exists; the queue configuration on $GX_BRANCH must already name base $GX_BRANCH (if not, land that change first)" \
		"$nq && test ! -e \"$GX_QUEUE_STATE\" && $cfg" "true"
	step "hold the queue (the labelled pull requests; the native queue is empty)" 'GX_QUEUE_ENGINE=batch @Q@ hold "cutover"' "test -e \"$GX_QUEUE_STATE\""
	step "the batch engine" "gh variable set QUEUE_ENGINE --body batch --repo $GX_REPO" \
		"test \"\$(gh api repos/$GX_REPO/actions/variables/QUEUE_ENGINE --jq .value)\" = batch"
	step "the ruleset: no merge_queue rule, updates of $GX_BRANCH only by the queue app, the required status pr" \
		"gh api -X PUT repos/$GX_REPO/rulesets/$GX_RULESET_ID --input ops/queue/ruleset-batch.json" \
		"$(rs_check false true pr)"
	autos=$(ghq pr list --repo "$GX_REPO" --state open --limit 200 --json number,autoMergeRequest --jq '.[]|select(.autoMergeRequest!=null)|.number') || autos=""
	for n in $autos; do
		step "pull request #$n: auto-merge off, label on" "gh pr merge $n --disable-auto --repo $GX_REPO && @Q@ add $n" \
			"gh pr view $n --repo $GX_REPO --json labels --jq '.labels[].name' | grep -qx $GX_QUEUE_LABEL"
	done
	step "release the held pull requests" "@Q@ release" "test ! -e \"$GX_QUEUE_STATE\""
}

plan_rollback() {
	local n rows
	rows=$(queued | cut -f1)
	step "refuse when a hold exists" "test ! -e \"$GX_QUEUE_STATE\"" "test ! -e \"$GX_QUEUE_STATE\""
	step "hold the queue (the labelled pull requests)" 'GX_QUEUE_ENGINE=batch @Q@ hold "rollback"' "test -e \"$GX_QUEUE_STATE\""
	step "the native engine" "gh variable set QUEUE_ENGINE --body native --repo $GX_REPO" \
		"test \"\$(gh api repos/$GX_REPO/actions/variables/QUEUE_ENGINE --jq .value)\" = native"
	step "the ruleset: the merge_queue rule back, no bypass, the required status gate" \
		"gh api -X PUT repos/$GX_REPO/rulesets/$GX_RULESET_ID --input ops/queue/ruleset-native.json" \
		"$(rs_check true false gate)"
	for n in $rows; do
		step "pull request #$n: label off, auto-merge on" "@Q@ remove $n && gh pr merge $n --auto --squash --repo $GX_REPO" \
			"test \"\$(gh pr view $n --repo $GX_REPO --json autoMergeRequest --jq '.autoMergeRequest!=null')\" = true"
	done
	step "drop the hold file without labelling anything again" "rm -f \"$GX_QUEUE_STATE\"" "test ! -e \"$GX_QUEUE_STATE\""
}

cmd_switch() { # cutover|rollback [--apply]
	local which=$1 apply=0 a
	shift
	for a in "$@"; do
		case "$a" in
		--apply) apply=1 ;;
		*) die "usage: queue.sh $which [--apply]" ;;
		esac
	done
	ruleset_id
	"plan_$which"
	if [ "$apply" = 1 ]; then
		echo "$which: applying"
		run_steps
	else
		echo "$which: the steps, nothing run (add --apply to run them)"
		print_steps 0
	fi
}

case "${1:-}" in
-h | --help) usage; exit 0 ;;
"") usage >&2; exit 2 ;;
esac
verb=$1
shift
command -v gh >/dev/null 2>&1 || die "gh not found"
init
case "$verb" in
status) cmd_status ;;
add) cmd_add "$@" ;;
remove) cmd_remove "$@" ;;
hold) cmd_hold "$@" ;;
release) cmd_release ;;
cutover | rollback) cmd_switch "$verb" "$@" ;;
*) usage >&2; exit 2 ;;
esac
