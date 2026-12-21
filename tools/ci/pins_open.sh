#!/usr/bin/env bash
# The pins workflow's `open` step (.github/workflows/pins.yml): commits the derived-pin patches the
# run measured and force-pushes them to `bot/pins` as one pull request, which the sweeper merges when green.
#
# The commit is made on main's CURRENT tip, never on the commit the run measured: a run that started
# on an older main and pushed after a newer pins pull request merged left the bot's pull request
# conflicting with main (12-04). Each patch is applied to the tip with a three-way merge; when one
# does not apply, or the tip already holds every change, nothing is pushed: the run of the newer
# commit (or the two-hourly backstop) measures again. When main moves between the fetch and the
# push, nothing is pushed either.
#
# The open bot/pins is not discarded: its changes to the kinds this run has no patch for (12-04: a run whose
# bench was not due wiped the bench rewrite a run a minute older had pushed) are carried onto the tip first,
# and this run's own patches then win for their kind. A carry that does not apply is dropped.
#
# Unchanged rules: never push over the bot's pull request while it is in the merge queue (a push takes
# it out); push with the App's token (a push with the workflow's own token starts no checks); while
# GX_QUEUE_HOLD is set, push and open but leave auto-merge off.
#
# Env: GH_TOKEN (the App's token), REPO (owner/name), GITHUB_SHA (the commit the run measured),
# HOLD (the queue hold's reason, or empty), PINS_REMOTE (default https://github.com/$REPO.git; the
# test points it at a local repository). The patches are in the working directory:
# pins.patch, m1-floors.patch, stream.patch, bench.patch, coverage.patch, analytics.patch, evidence.patch, parity.patch,
# deck-cost.patch, drift.patch; held.md, when present, lists the
# bench rows kept at their old pin (over tolerance, owner 12-08 A5) and goes into the commit and pull request body.
set -euo pipefail

# carry PATCH PART PATH...: when this run has no PATCH, the open bot/pins's change to PATH... (since its base on
# main) goes onto the tip. Needs $base, $pending, $tip and $what from main. A carry that does not apply is
# undone alone: the tree goes back to its snapshot from before it, so the carries before it stay (`git apply
# --3way` stages what it applies, so the index holds them).
carry() {
	local patch=$1 part=$2 snap
	shift 2
	[ ! -f "$patch" ] && [ -n "$base" ] || return 0
	git diff --binary --no-renames "$base" "$pending" -- "$@" >carry.patch
	if [ -s carry.patch ]; then
		snap=$(git write-tree)
		if git apply --3way carry.patch; then
			what="${what:+$what and }$part (carried)"
		else
			echo "::notice title=pins carry dropped::the open bot/pins's change to $part does not apply to main's tip ${tip::10}; the other carries stay; a newer run measures it again"
			git read-tree --reset -u "$snap"
		fi
	fi
	rm -f carry.patch
}

# One function, read whole before it runs: the checkout of main's tip below may change this file.
main() {
	remote=${PINS_REMOTE:-https://github.com/${REPO}.git}
	measured=${GITHUB_SHA:?}

	pr=$(gh pr list -R "$REPO" --head bot/pins --state open --json number --jq '.[0].number')
	if [ -n "$pr" ]; then
		queued=$(gh api graphql -f query="{repository(owner:\"${REPO%%/*}\",name:\"${REPO##*/}\"){pullRequest(number:$pr){mergeQueueEntry{state}}}}" --jq '.data.repository.pullRequest.mergeQueueEntry.state // empty')
		if [ -n "$queued" ]; then
			echo "pins: #$pr is in the merge queue ($queued); not pushing over it"
			exit 0
		fi
		# Every force-push restarts the pull request's gate run, and a run on each push to main (about 40 an
		# hour) cancelled every gate run before it finished, so the pins never landed (12-06). A pull request
		# whose latest gate run is in progress is left alone: a green pull request merges on the CI it has.
		running=$(gh run list -R "$REPO" --workflow gate.yml --branch bot/pins --limit 1 --json status --jq '.[0].status // empty')
		if [ -n "$running" ] && [ "$running" != "completed" ]; then
			echo "pins: #$pr's gate run is $running; not pushing over it"
			exit 0
		fi
	fi

	if [ -z "${PINS_REMOTE:-}" ]; then
		git config --local http.https://github.com/.extraheader "AUTHORIZATION: basic $(printf 'x-access-token:%s' "$GH_TOKEN" | base64 -w0)"
	fi
	git fetch -q "$remote" main
	tip=$(git rev-parse FETCH_HEAD)
	if [ "$tip" != "$measured" ]; then
		echo "pins: main moved from ${measured::10} to ${tip::10} during the run; the patches go on main's tip"
	fi
	git checkout -q --detach "$tip"

	what=""
	cause=""
	# The open bot/pins carries changes of kinds this run did not re-measure (a run whose bench was not due
	# once force-pushed over the bench rewrite a run a minute older had pushed, 12-04). Carry those forward
	# onto the tip first; this run's own patches then win for their kind. A carry that does not apply is
	# dropped: a newer run measures that kind again.
	if [ -n "$(git ls-remote "$remote" refs/heads/bot/pins)" ] && git fetch -q --depth=200 "$remote" main &&
		git fetch -q --depth=200 "$remote" bot/pins; then
		pending=$(git rev-parse FETCH_HEAD)
		base=$(git merge-base "$tip" "$pending" || true)
		carry pins.patch "the census floors" crates/gx-compile/tests/census.counts crates/gx-compile/tests/census.ids \
			docs/hld/spec/strength.json docs/proving.md 'docs/img/proving-*.svg'
		carry m1-floors.patch "the M1 floors" crates/gx-bench/tests/m1/m1.floors
		carry stream.patch "the event-stream pins" crates/gx-bench/tests/stream_hash.pins
		carry bench.patch "the bench baseline and pages" docs/hld/spec/bench-baseline.json docs/hld/spec/bench-manifest.json \
			docs/bench ':(exclude)docs/bench/deck-cost*' docs/blog docs/hld/17-wire-protocol.md docs/hld/img/17-answer.svg
		carry coverage.patch "the coverage row" docs/hld/spec/coverage.json docs/coverage.md 'docs/img/coverage-*.svg'
		carry analytics.patch "the analytics snapshot" docs/hld/spec/analytics.json docs/analytics.md 'docs/img/analytics-*.svg' \
			'docs/analytics/*.md' docs/hld/img/16-ledger.svg docs/roadmap.md docs/img/roadmap.svg \
			README.md docs/hld/16-scenarios.md docs/hld/19-analytics.md
		carry evidence.patch "the evidence row" docs/hld/spec/evidence.json docs/compliance.md docs/img/analytics-burndown.svg \
			README.md docs/quickstart.md docs/hld/02-ir-program-filters.md docs/hld/16-scenarios.md docs/hld/19-analytics.md
		carry parity.patch "the parity summary" docs/hld/spec/parity-latest.json
		# the per-deck table lives under docs/bench but is its own part: the bench carry above leaves it out, so a
		# run with a fresh table and no bench applies its own over main, never over a carried older table
		carry deck-cost.patch "the per-deck cost table" docs/bench/deck-cost.json docs/bench/deck-cost.md
		# the chained drift's ledger and page (#4348), the same: docs/bench/deck-cost* is not the bench's
		carry drift.patch "the chained drift" docs/bench/deck-cost-merges.json docs/bench/deck-cost-drift.md
	fi
	for f in pins.patch m1-floors.patch stream.patch bench.patch coverage.patch analytics.patch evidence.patch parity.patch deck-cost.patch drift.patch; do
		[ -f "$f" ] || continue
		# A patch that does not apply is undone and skipped: it must not drop the patches after it (12-06: a
		# conflicting coverage.patch dropped a fresh bench re-pin). The tree is snapshotted before each apply
		# because a failed three-way apply leaves conflict markers and index stages behind.
		git add -A -- crates docs
		snap=$(git write-tree)
		c=""
		[ "$f" != stream.patch ] || c=$(python3 -I tools/ci/stream_cause.py stream.patch --tip "$tip" 2>/dev/null || true)
		if ! git apply --3way "$f"; then
			git read-tree --reset -u "$snap"
			echo "::notice title=pins part skipped::$f does not apply to main's tip ${tip::10}; its part is left out and the run of a newer commit measures it again"
			rm "$f"
			continue
		fi
		rm "$f"
		[ -z "$c" ] || cause=$c
		case "$f" in
		pins.patch) part="the census floors" ;;
		m1-floors.patch) part="the M1 floors" ;;
		stream.patch) part="the event-stream pins" ;;
		bench.patch) part="the bench baseline and pages" ;;
		coverage.patch) part="the coverage row" ;;
		evidence.patch) part="the evidence row" ;;
		parity.patch) part="the parity summary" ;;
		deck-cost.patch) part="the per-deck cost table" ;;
		drift.patch) part="the chained drift" ;;
		*) part="the analytics snapshot" ;;
		esac
		what="${what:+$what and }$part"
	done
	# The bench pages and the article figures are drawn from the tree, so a bench change carried or applied onto
	# a newer tip is redrawn there (12-07, #3106: a carried baseline left a "moved since" chart page.py no longer
	# draws, and bench-pages failed). Both generators read only committed files.
	if [ -f tools/bench/page.py ] && ! git diff --quiet "$tip" -- docs/hld/spec/bench-baseline.json docs/bench; then
		python3 -I tools/bench/article_charts.py >/dev/null
		python3 -I tools/bench/page.py >/dev/null
	fi
	git add -A -- crates docs
	if git diff --cached --quiet; then
		echo "pins: main's tip ${tip::10} already holds $what; nothing to push"
		exit 0
	fi
	held=""
	[ ! -s held.md ] || held=$(cat held.md)
	set -- -m "pins: re-pin $what to main at ${tip::10} (measured at ${measured::10})"
	[ -z "$held" ] || set -- "$@" -m "$held"
	[ -z "$cause" ] || set -- "$@" -m "$cause"
	git -c user.name="gaussian-pins[bot]" -c user.email="gaussian-pins[bot]@users.noreply.github.com" \
		commit -q "$@"

	now=$(git ls-remote "$remote" refs/heads/main | cut -f1)
	if [ "$now" != "$tip" ]; then
		echo "::notice title=pins not pushed::main moved to ${now::10} while the patches were applied; the next run pushes"
		exit 0
	fi
	git push -q --force "$remote" HEAD:refs/heads/bot/pins
	title="pins: re-pin $what"
	body="The pins workflow re-pinned $what, measured at ${measured}, on main at ${tip}. Only this workflow writes them (tools/ci/pins.py)."
	[ -z "$held" ] || body="$body

$held"
	[ -z "$cause" ] || body="$body

$cause"
	if [ -n "$pr" ]; then
		gh pr edit "$pr" -R "$REPO" --title "$title" --body "$body"
	else
		pr=$(gh pr create -R "$REPO" --head bot/pins --base main --title "$title" --body "$body" | grep -o '[0-9]*$')
	fi
	if [ -n "${HOLD:-}" ]; then
		echo "pins: the queue is held ($HOLD); #$pr is not put on auto-merge"
		exit 0
	fi
	# At most one pins merge an hour (owner 12-04, D-PINS-HOURLY): each one takes a queue slot, and one armed
	# while a pipeline pull request waits alone joins its group. Inside the gap the pull request stays open and
	# up to date; the first run after the gap turns auto-merge on.
	last=$(gh pr list -R "$REPO" --head bot/pins --state merged --limit 1 --json mergedAt --jq '.[0].mergedAt // empty')
	if [ -n "$last" ]; then
		age=$(( $(date -u +%s) - $(date -u -d "$last" +%s) ))
		if [ "$age" -lt "${PINS_MIN_GAP_S:-3600}" ]; then
			echo "pins: the last pins merge was ${age}s ago (gap ${PINS_MIN_GAP_S:-3600}s); #$pr is not put on auto-merge yet"
			exit 0
		fi
	fi
	# Native auto-merge is off (owner 12-04: no merge queue); the sweeper merges a green #$pr.
	echo "pins: #$pr is open and up to date; the sweeper merges it once its checks are green"
	exit 0
}

main "$@"
