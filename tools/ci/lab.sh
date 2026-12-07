#!/usr/bin/env bash
# lab.sh: a lab for the merge queue on a branch, with synthetic pull requests.
#
#   tools/ci/lab.sh setup [--apply]            create the lab branch and the two labels
#   tools/ci/lab.sh ruleset [--delete] [--apply]   print (or create, or remove) the lab ruleset
#   tools/ci/lab.sh case NAME [--apply]        create the branches and pull requests of one case
#   tools/ci/lab.sh run NAME [--apply]         case, queue, wait, then teardown on any exit
#   tools/ci/lab.sh list                     the recorded pull requests and their state
#   tools/ci/lab.sh teardown [--apply]         close, delete and forget everything the lab made
#   tools/ci/lab.sh --help
#
# The lab proves batching, splitting and the ruleset on a branch (queue-lab) cut from main, with
# synthetic pull requests, before main rides the queue, and again whenever the queue's settings
# change. Every verb that writes prints its commands and changes nothing unless --apply is given;
# list, and each verb's dry run, only read.
#
# setup creates the labels `queue` and `owner-ok` when missing, and the lab branch from
# origin/main in a scratch clone under the state directory (never in the caller's checkout),
# with one commit that copies tools/ci/labkit/ to tools/ci/lab/ (so the gate's lab hook,
# tools/ci/lab/test_lab.py, exists on that branch only) and an empty tools/ci/lab/parts/. It
# refuses when the branch already exists.
#
# ruleset prints the body of a lab ruleset: ops/queue/ruleset-batch.json named queue-lab and
# applying to the lab branch only, and the command that creates it. With --apply it creates it
# and records the id; `ruleset --delete --apply` removes it. It is the owner's to run.
#
# case creates one case's branches (lab/CASE-N-STAMP, cut from the lab branch in the scratch
# clone, one commit each) and their pull requests to the lab branch (title `lab CASE N`), prints
# the pull request numbers in the order to queue them and what the lab expects, and records them
# in the state directory (cases.tsv: case, number, branch, role). It does not queue them. A part
# is a file tools/ci/lab/parts/ID.txt of key=value lines, a note a file tools/ci/lab/notes/ID.md
# that touches no crate. The cases:
#   docs       3 notes
#   one        1 note
#   crate      1 test file in one crate
#   pair       2 parts of weight 60, each green alone, red together
#   textual    2 pull requests rewriting the one line of tools/ci/lab/budget.txt
#   culprit    8: 7 notes and, fifth, 1 part with culprit=1
#   timeout    3: 2 notes and 1 part with timeout_once=1
#   hotfix     2 notes and 1 note on a hotfix/lab-STAMP branch, queued last
#   protected  1 pull request that adds a comment line to .github/CODEOWNERS
#   draft      1 note, opened as a draft
#   handmerge  1 note, for a hand merge against the lab ruleset
#
# A case that fails part-way (a push or a pull request that is refused) closes the pull requests it
# opened, deletes its branches and forgets its rows.
#
# run NAME is case, queue, wait, then teardown: the teardown runs on every way out (the case
# finished or failed, the wait timed out, INT, TERM or HUP), so a run leaves no pull request open
# and no lab branch behind. It needs setup first, and a run ends the lab branch too. Exit status:
# 0 when every pull request ended in time; 1 otherwise; 130, 143 or 129 when interrupted.
#
# teardown closes the open recorded pull requests, removes the recorded ruleset, deletes the
# lab/*, hotfix/lab-* and lab branches, and clears the state directory.
#
# Settings (environment variables, each with a discovered default):
#   GX_REPO          OWNER/NAME (default: the origin remote's)
#   GX_LAB_REMOTE    the remote the scratch clone is made from and pushed to (default: the origin remote's URL)
#   GX_LAB_BRANCH    the lab branch (default: queue-lab)
#   GX_LAB_DIR       the state directory, never in the repository (default: $HOME/.config/gaussian/queue-lab)
#   GX_BRANCH        the default branch the lab branch is cut from (default: main)
#   GX_LAB_KIT       the lab's test files (default: tools/ci/labkit of this checkout)
#   GX_LAB_STAMP     the stamp in branch names (default: the UTC time)
#   GX_LAB_QUEUE     the tool run queues with, called as `QUEUE add N...` (default: tools/ci/queue.sh)
#   GX_LAB_WAIT      seconds run waits for its pull requests to end (default: 3600)
#   GX_LAB_POLL      seconds between run's looks (default: 30)
#
# Exit status: 0 done; 1 refused or a step failed; 2 usage or environment.
set -u
SELF=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
ROOT=$(cd "$(dirname "$0")/../.." && pwd)

usage() { sed -n '2,/^[^#]/{/^#/s/^# \{0,1\}//p}' "$SELF"; }
die() { echo "lab: $*" >&2; exit 2; }
# ghq: gh that never reads the caller's stdin, so it is safe inside a while-read loop.
ghq() { gh "$@" </dev/null; }

APPLY=0
DELETE=0

init() {
	local url=""
	if [ -z "${GX_REPO:-}" ] || [ -z "${GX_LAB_REMOTE:-}" ]; then
		url=$(git -C "$ROOT" remote get-url origin 2>/dev/null) || url=""
	fi
	if [ -z "${GX_REPO:-}" ]; then
		GX_REPO=$(printf '%s\n' "$url" | sed -E 's#^.*[:/]([^/:]+/[^/]+)$#\1#; s#\.git$##')
		case "$GX_REPO" in */*) ;; *) die "cannot discover the repository; set GX_REPO=OWNER/NAME" ;; esac
	fi
	GX_LAB_REMOTE=${GX_LAB_REMOTE:-$url}
	[ -n "$GX_LAB_REMOTE" ] || die "cannot discover the remote; set GX_LAB_REMOTE"
	GX_LAB_BRANCH=${GX_LAB_BRANCH:-queue-lab}
	GX_LAB_DIR=${GX_LAB_DIR:-$HOME/.config/gaussian/queue-lab}
	GX_BRANCH=${GX_BRANCH:-main}
	GX_LAB_KIT=${GX_LAB_KIT:-$ROOT/tools/ci/labkit}
	GX_LAB_STAMP=${GX_LAB_STAMP:-$(date -u +%Y%m%d%H%M%S)}
	GX_LAB_QUEUE=${GX_LAB_QUEUE:-$ROOT/tools/ci/queue.sh}
	GX_LAB_WAIT=${GX_LAB_WAIT:-3600}
	GX_LAB_POLL=${GX_LAB_POLL:-30}
	CLONE=$GX_LAB_DIR/clone
	CASES=$GX_LAB_DIR/cases.tsv
	RULESET_ID_FILE=$GX_LAB_DIR/ruleset-id
	RULESET_FILE=${GX_LAB_RULESET_FILE:-$ROOT/ops/queue/ruleset-batch.json}
	LGIT=(git -C "$CLONE" -c user.name=gx-lab -c user.email=lab@example.invalid)
	export GX_REPO GX_LAB_REMOTE GX_LAB_BRANCH GX_LAB_DIR GX_BRANCH GX_LAB_KIT GX_LAB_STAMP
}

# run CMD...: print the command; run it only with --apply.
run() {
	echo "+ $*"
	[ "$APPLY" = 1 ] || return 0
	"$@"
}

# parse_flags VERB ALLOW_DELETE ARGS...: sets APPLY (and DELETE).
parse_flags() {
	local verb=$1 del=$2 a
	shift 2
	for a in "$@"; do
		case "$a" in
		--apply) APPLY=1 ;;
		--delete) [ "$del" = 1 ] || die "usage: lab.sh $verb [--apply]"; DELETE=1 ;;
		*) die "usage: lab.sh $verb$([ "$del" = 1 ] && echo ' [--delete]') [--apply]" ;;
		esac
	done
}

branch_exists() { git ls-remote --exit-code --heads "$GX_LAB_REMOTE" "$1" >/dev/null 2>&1; }

ensure_clone() {
	if [ -d "$CLONE/.git" ]; then
		git -C "$CLONE" fetch -q origin || return 1
	else
		mkdir -p "$GX_LAB_DIR" && git clone -q "$GX_LAB_REMOTE" "$CLONE" || return 1
	fi
}

# ---- setup

cmd_setup() {
	parse_flags setup 0 "$@"
	local have name
	if branch_exists "$GX_LAB_BRANCH"; then
		echo "lab: the branch $GX_LAB_BRANCH already exists on $GX_LAB_REMOTE; tear it down first" >&2
		return 1
	fi
	have=$(ghq label list --repo "$GX_REPO" --limit 200 --json name --jq '.[].name') || die "gh could not list the labels"
	for name in queue owner-ok; do
		if grep -qx "$name" <<<"$have"; then echo "label $name: present"; else
			run gh label create "$name" --repo "$GX_REPO" --color 0e8a16 --description "merge queue lab"
		fi
	done
	[ -d "$GX_LAB_KIT" ] || die "no lab kit at $GX_LAB_KIT"
	echo "+ ensure a scratch clone of $GX_LAB_REMOTE at $CLONE"
	if [ "$APPLY" = 1 ]; then ensure_clone || return 1; fi
	run "${LGIT[@]}" checkout -q -B "$GX_LAB_BRANCH" "origin/$GX_BRANCH"
	run mkdir -p "$CLONE/tools/ci/lab/parts"
	echo "+ copy the files of $GX_LAB_KIT to $CLONE/tools/ci/lab/ (not __pycache__)"
	if [ "$APPLY" = 1 ]; then
		find "$GX_LAB_KIT" -maxdepth 1 -type f -exec cp {} "$CLONE/tools/ci/lab/" \; || return 1
	fi
	run touch "$CLONE/tools/ci/lab/parts/.keep"
	run "${LGIT[@]}" add tools/ci/lab
	run "${LGIT[@]}" commit -q -m "lab: the gate's lab hook and an empty parts directory"
	run "${LGIT[@]}" push -q origin "$GX_LAB_BRANCH"
	[ "$APPLY" = 1 ] || echo "setup: nothing changed (add --apply)"
}

# ---- ruleset

lab_ruleset_body() {
	command -v jq >/dev/null 2>&1 || die "jq not found"
	jq --arg name queue-lab --arg ref "refs/heads/$GX_LAB_BRANCH" \
		'.name = $name | .conditions.ref_name.include = [$ref]' "$RULESET_FILE"
}

cmd_ruleset() {
	parse_flags ruleset 1 "$@"
	local id
	if [ "$DELETE" = 1 ]; then
		[ -r "$RULESET_ID_FILE" ] || { echo "lab: no recorded lab ruleset ($RULESET_ID_FILE)" >&2; return 1; }
		id=$(<"$RULESET_ID_FILE")
		run gh api -X DELETE "repos/$GX_REPO/rulesets/$id"
		if [ "$APPLY" = 1 ]; then rm -f "$RULESET_ID_FILE"; else echo "ruleset: nothing changed (add --apply)"; fi
		return 0
	fi
	# One lab ruleset per lab branch: a second create is refused by the API (422), so an existing one
	# with the lab branch's name is reported and recorded instead.
	id=$(ghq api "repos/$GX_REPO/rulesets" --jq ".[]|select(.name==\"$GX_LAB_BRANCH\")|.id" | head -n 1) || id=""
	if [ -n "$id" ]; then
		echo "ruleset: already exists, id $id (nothing to do; \`ruleset --delete --apply\` removes it)"
		if [ "$APPLY" = 1 ]; then mkdir -p "$GX_LAB_DIR" && printf '%s\n' "$id" >"$RULESET_ID_FILE"; fi
		return 0
	fi
	lab_ruleset_body || return 1
	echo "+ gh api -X POST repos/$GX_REPO/rulesets --input - --jq .id"
	if [ "$APPLY" = 1 ]; then
		id=$(lab_ruleset_body | gh api -X POST "repos/$GX_REPO/rulesets" --input - --jq .id) || return 1
		[ -n "$id" ] || return 1
		mkdir -p "$GX_LAB_DIR" && printf '%s\n' "$id" >"$RULESET_ID_FILE" || return 1
		echo "ruleset: created $id"
	else
		echo "ruleset: nothing changed (add --apply)"
	fi
}

# ---- case

# case_roles NAME: one role per pull request, in the order to queue them.
case_roles() {
	case "$1" in
	docs) echo "note note note" ;;
	one) echo "note" ;;
	crate) echo "crate" ;;
	pair) echo "part60 part60" ;;
	textual) echo "textual textual" ;;
	culprit) echo "note note note note culprit note note note" ;;
	timeout) echo "note note timeout" ;;
	hotfix) echo "note note hotfix" ;;
	protected) echo "protected" ;;
	draft) echo "draft" ;;
	handmerge) echo "note" ;;
	*) return 1 ;;
	esac
}

case_expect() {
	case "$1" in
	docs) echo "one batch of 3; the test group says SKIP (no crate changed) in pr; bench skipped in the batch" ;;
	one) echo "a batch of one is still tested on a queue branch, not on the pull request itself" ;;
	crate) echo "pr tests one crate; the batch runs everything" ;;
	pair) echo "each pr green; together the batch is red; one leaves, one merges" ;;
	textual) echo "intersect.py says TEXTUAL; the queue holds the second and drops it when the first merges" ;;
	culprit) echo "red batch, split, exactly that one leaves, 7 merge, at most 4 gate runs" ;;
	timeout) echo "the batch's first attempt times out in static, that job re-runs once, no split, 3 merge" ;;
	hotfix) echo "queued last, the hotfix lands in the next batch first" ;;
	protected) echo "queue.sh add refuses it without owner-ok" ;;
	draft) echo "no gate job starts at all" ;;
	handmerge) echo "with the lab ruleset on, gh pr merge by hand is refused once pr is green" ;;
	esac
}

# put_file PATH CONTENT: relative to the clone; prints, writes only with --apply.
put_file() {
	echo "+ write $1"
	[ "$APPLY" = 1 ] || return 0
	mkdir -p "$(dirname "$CLONE/$1")" && printf '%s' "$2" >"$CLONE/$1"
}

# write_role ROLE ID INDEX: the files one pull request changes.
write_role() {
	local role=$1 id=$2 n=$3 d=tools/ci/lab
	case "$role" in
	note | hotfix | draft) put_file "$d/notes/$id.md" "synthetic note $id
" ;;
	part60) put_file "$d/parts/$id.txt" "weight=60
" ;;
	culprit) put_file "$d/parts/$id.txt" "culprit=1
" ;;
	timeout) put_file "$d/parts/$id.txt" "timeout_once=1
" ;;
	crate) put_file "crates/gx-log/tests/lab_$id.rs" "gx_alloc::install!();

#[test]
fn lab_trivial() {}
" ;;
	textual) put_file "$d/budget.txt" "100 lab $id
" ;;
	protected)
		echo "+ append a comment line to .github/CODEOWNERS"
		if [ "$APPLY" = 1 ]; then printf '# lab %s\n' "$id" >>"$CLONE/.github/CODEOWNERS" || return 1; fi
		;;
	*) die "no such role $role (pull request $n)" ;;
	esac
}

# What one case invocation has made so far, for case_abort.
CASE_PRS=()
CASE_BRANCHES=()
CASE_ROWS=0

# case_abort: a case that failed part-way closes the pull requests it opened, deletes the branches it
# pushed and forgets its rows, so nothing is left for a hand teardown (#799).
case_abort() {
	local n b
	echo "lab: the case failed part-way; closing what it opened" >&2
	for n in ${CASE_PRS[@]+"${CASE_PRS[@]}"}; do
		ghq pr close "$n" --repo "$GX_REPO" || echo "lab: could not close #$n" >&2
	done
	for b in ${CASE_BRANCHES[@]+"${CASE_BRANCHES[@]}"}; do
		"${LGIT[@]}" push -q origin --delete "$b" || echo "lab: could not delete $b" >&2
	done
	if [ -f "$CASES" ]; then
		if [ "$CASE_ROWS" -gt 0 ]; then
			head -n "$CASE_ROWS" "$CASES" >"$CASES.new" && mv "$CASES.new" "$CASES"
		else
			rm -f "$CASES"
		fi
	fi
}

cmd_case() {
	local rc
	case_build "$@"
	rc=$?
	if [ "$rc" -ne 0 ] && [ "$APPLY" = 1 ]; then case_abort; fi
	return "$rc"
}

case_build() {
	[ $# -ge 1 ] || die "usage: lab.sh case NAME [--apply]"
	local name=$1 roles role n=0 id branch url num order="" want
	shift
	parse_flags case 0 "$@"
	roles=$(case_roles "$name") || die "no such case '$name' (docs one crate pair textual culprit timeout hotfix protected draft handmerge)"
	if [ "$APPLY" = 1 ]; then
		branch_exists "$GX_LAB_BRANCH" || { echo "lab: no branch $GX_LAB_BRANCH on $GX_LAB_REMOTE; run setup first" >&2; return 1; }
		ensure_clone || return 1
		mkdir -p "$GX_LAB_DIR"
		if [ -f "$CASES" ]; then CASE_ROWS=$(($(wc -l <"$CASES"))); else CASE_ROWS=0; fi
	else
		echo "+ git -C $CLONE fetch -q origin"
	fi
	for role in $roles; do
		n=$((n + 1))
		id=${name}_${n}_$GX_LAB_STAMP
		branch=lab/$name-$n-$GX_LAB_STAMP
		[ "$role" != hotfix ] || branch=hotfix/lab-$GX_LAB_STAMP
		run "${LGIT[@]}" checkout -q -B "$branch" "origin/$GX_LAB_BRANCH" || return 1
		write_role "$role" "$id" "$n" || return 1
		run "${LGIT[@]}" add -A || return 1
		run "${LGIT[@]}" commit -q -m "lab $name $n" || return 1
		[ "$APPLY" != 1 ] || CASE_BRANCHES+=("$branch")
		run "${LGIT[@]}" push -q origin "$branch" || return 1
		want=(--repo "$GX_REPO" --base "$GX_LAB_BRANCH" --head "$branch" --title "lab $name $n"
			--body "A synthetic pull request of the queue lab (case $name, number $n). It never merges to $GX_BRANCH.")
		[ "$role" != draft ] || want+=(--draft)
		if [ "$APPLY" = 1 ]; then
			echo "+ gh pr create ${want[*]}"
			url=$(gh pr create "${want[@]}" </dev/null | tail -n 1) || return 1
			num=${url##*/}
			[[ $num =~ ^[0-9]+$ ]] || { echo "lab: gh did not print a pull request url: $url" >&2; return 1; }
			CASE_PRS+=("$num")
			printf '%s\t%s\t%s\t%s\n' "$name" "$num" "$branch" "$role" >>"$CASES" || return 1
			order="$order #$num"
		else
			echo "+ gh pr create ${want[*]}"
		fi
	done
	if [ "$APPLY" = 1 ]; then
		echo "case $name: queue in this order:$order"
	else
		echo "case $name: nothing changed (add --apply)"
	fi
	echo "expect: $(case_expect "$name")"
}

# ---- list

cmd_list() {
	[ $# -eq 0 ] || die "usage: lab.sh list"
	[ -s "$CASES" ] || { echo "no recorded cases ($CASES)"; return 0; }
	local c n b r st labels pr gate
	while IFS=$'\t' read -r c n b r; do
		[ -n "$n" ] || continue
		st=$(ghq pr view "$n" --repo "$GX_REPO" --json state --jq .state) || st=unknown
		labels=$(ghq pr view "$n" --repo "$GX_REPO" --json labels --jq '[.labels[].name]|join(",")') || labels=""
		pr=$(ghq pr view "$n" --repo "$GX_REPO" --json statusCheckRollup --jq \
			'[.statusCheckRollup[]|select((.name // .context)=="pr")|(.conclusion // .state)]|first // "none"') || pr=unknown
		gate=$(ghq pr view "$n" --repo "$GX_REPO" --json statusCheckRollup --jq \
			'[.statusCheckRollup[]|select((.name // .context)=="gate")|(.conclusion // .state)]|first // "none"') || gate=unknown
		echo "#$n  $c ($r)  $b  $st  labels: ${labels:-none}  pr: $pr  gate: $gate"
	done <"$CASES"
}

# ---- teardown

cmd_teardown() {
	parse_flags teardown 0 "$@"
	local c n b r st id br
	if [ -s "$CASES" ]; then
		while IFS=$'\t' read -r c n b r; do
			[ -n "$n" ] || continue
			st=$(ghq pr view "$n" --repo "$GX_REPO" --json state --jq .state) || st=unknown
			if [ "$st" = OPEN ]; then run gh pr close "$n" --repo "$GX_REPO" </dev/null || return 1; else echo "#$n: $st, left as it is"; fi
		done <"$CASES"
	else
		echo "no recorded pull requests"
	fi
	if [ -r "$RULESET_ID_FILE" ]; then
		id=$(<"$RULESET_ID_FILE")
		run gh api -X DELETE "repos/$GX_REPO/rulesets/$id" || return 1
	fi
	if [ "$APPLY" = 1 ]; then ensure_clone || return 1; fi
	while read -r br; do
		[ -n "$br" ] || continue
		run "${LGIT[@]}" push -q origin --delete "$br" || return 1
	done < <(git ls-remote --heads "$GX_LAB_REMOTE" 'refs/heads/lab/*' 'refs/heads/hotfix/lab-*' "refs/heads/$GX_LAB_BRANCH" |
		sed -E 's#^[0-9a-f]+[[:space:]]+refs/heads/##')
	if [ "$APPLY" = 1 ]; then
		rm -rf "$CLONE"
		rm -f "$CASES" "$RULESET_ID_FILE"
		rmdir "$GX_LAB_DIR" 2>/dev/null
		echo "teardown: done"
	else
		echo "+ remove the clone, cases.tsv and the ruleset id from $GX_LAB_DIR"
		echo "teardown: nothing changed (add --apply)"
	fi
}

# ---- run

# run_end: the EXIT trap of a run. Whatever ended it (done, failed, interrupted), tear the lab down and
# leave with the run's own status.
run_end() {
	local rc=$?
	trap - EXIT INT TERM HUP
	echo "run: ended with status $rc; tearing the lab down" >&2
	APPLY=1
	if ! cmd_teardown --apply; then
		echo "lab: the teardown failed; run: tools/ci/lab.sh teardown --apply" >&2
		[ "$rc" -ne 0 ] || rc=1
	fi
	exit "$rc"
}

# run_wait ROW0: until none of the pull requests recorded after row ROW0 is open, or GX_LAB_WAIT seconds.
run_wait() {
	local row0=$1 waited=0 open c n b r st
	while :; do
		open=0
		while IFS=$'\t' read -r c n b r; do
			[ -n "$n" ] || continue
			st=$(ghq pr view "$n" --repo "$GX_REPO" --json state --jq .state) || st=unknown
			[ "$st" != OPEN ] || open=$((open + 1))
		done < <(tail -n +$((row0 + 1)) "$CASES")
		if [ "$open" -eq 0 ]; then echo "run: every pull request has ended"; return 0; fi
		if [ "$waited" -ge "$GX_LAB_WAIT" ]; then
			echo "lab: $open pull request(s) still open after ${GX_LAB_WAIT}s" >&2
			return 1
		fi
		sleep "$GX_LAB_POLL"
		waited=$((waited + GX_LAB_POLL))
	done
}

cmd_run() {
	[ $# -ge 1 ] || die "usage: lab.sh run NAME [--apply]"
	local name=$1 row0=0 nums
	shift
	parse_flags run 0 "$@"
	case_roles "$name" >/dev/null || die "no such case '$name'"
	if [ "$APPLY" != 1 ]; then
		echo "+ lab.sh case $name --apply"
		echo "+ $GX_LAB_QUEUE add <the case's pull requests, in order>"
		echo "+ wait up to ${GX_LAB_WAIT}s for every one to end"
		echo "+ lab.sh teardown --apply (always: on success, failure, INT, TERM and HUP)"
		echo "run: nothing changed (add --apply)"
		return 0
	fi
	[ ! -f "$CASES" ] || row0=$(($(wc -l <"$CASES")))
	trap run_end EXIT
	trap 'exit 130' INT
	trap 'exit 143' TERM
	trap 'exit 129' HUP
	cmd_case "$name" --apply || return 1
	nums=$(tail -n +$((row0 + 1)) "$CASES" | cut -f2)
	# shellcheck disable=SC2086
	"$GX_LAB_QUEUE" add $nums </dev/null || return 1
	run_wait "$row0"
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
setup) cmd_setup "$@" ;;
ruleset) cmd_ruleset "$@" ;;
case) cmd_case "$@" ;;
run) cmd_run "$@" ;;
list) cmd_list "$@" ;;
teardown) cmd_teardown "$@" ;;
*) usage >&2; exit 2 ;;
esac
