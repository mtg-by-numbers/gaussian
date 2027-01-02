#!/usr/bin/env bash
# The gate: run the pull request set before opening a PR; the sweeper merges a PR on its green `pr` check (AGENTS.md).
# CI runs this same script, one group per job (.github/workflows/gate.yml).
#
#   tools/gate.sh                       # the pull request set: static, lint, then test --pr against origin/main
#   tools/gate.sh --group static|lint|test|bench [--shard I/K] [--base SHA] [--pr]
#
# The 2-hourly run on main runs all four groups (test in shards; bench skips, GX_BENCH=off, unless the run
# was dispatched with bench=true) and one verdict job joins them
# (tools/ci/verdict.py). `--pr` runs `test` over the crates the diff since --base touches (a diff
# of the gate's own machinery runs the whole list); `bench` is not part of the pull request set.
# Every group ends with tree-unchanged: a step that wrote a tracked file fails the run, naming it.
# Every group first runs toolchain-pin and toolchain (cheap, cached): the pinned Python, Node and
# bazelisk (tools/toolchain.toml) and the static checks' tools (tools/static/tools.sh).
#
# The last lines are `gate: total Ns`, then `gate: PASS`, `gate: FAIL <step>`, `gate: SKIP <reason>`
# (the group had nothing to run) or `gate: TIMEOUT <what>`; the exit status is 0 on PASS and SKIP,
# 1 otherwise. With GITHUB_OUTPUT set the verdict is also appended as `verdict=...` (and `vI=...`
# for shard I). CI runs a group under `timeout --signal=TERM --kill-after=20 540`: on TERM the
# script stops its step, prints `gate: TIMEOUT <group> deadline (in step <name>)` and exits 124.
# GATE_MODE (pr or full) is exported to the steps.
#
# Each step prints its tier: `hard` must pass; `ratchet` fails only on a violation
# not in its baseline (tools/static/baseline/); `report` never fails. Report-only checks
# (coverage, mutants) are not here: tools/static/report.sh, the `report` CI job.
set -uo pipefail

cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export GX_TOOLS=${GX_TOOLS:-$HOME/.cache/gaussian/tools}

GROUP="" SHARD="" BASE="" PR=0
usage() {
	echo "usage: tools/gate.sh [--group static|lint|test|bench [--shard I/K] [--base SHA] [--pr]]" >&2
	exit 2
}
while [ $# -gt 0 ]; do
	case $1 in
	--group) [ $# -ge 2 ] || usage; GROUP=$2; shift 2 ;;
	--shard) [ $# -ge 2 ] || usage; SHARD=$2; shift 2 ;;
	--base) [ $# -ge 2 ] || usage; BASE=$2; shift 2 ;;
	--pr) PR=1; shift ;;
	*) usage ;;
	esac
done
case $GROUP in
"" | static | lint | test | bench) ;;
*) usage ;;
esac
if [ -n "$SHARD" ] && ! [[ $SHARD =~ ^([0-9]+)/([0-9]+)$ ]]; then usage; fi
SHARD_I=${BASH_REMATCH[1]:-}
RUN=("$GROUP")
if [ -z "$GROUP" ]; then
	RUN=(static lint test)
	PR=1
	echo "gate: the pull request set (static, lint, test over the changed crates); the 2-hourly run on main runs the rest (test in full, bench)"
fi
if [ "$PR" = 1 ]; then
	export GATE_MODE=pr
	[ -n "$BASE" ] || BASE=origin/main
else
	export GATE_MODE=full
fi

mkdir -p .spike
TMO_FILE=$PWD/.spike/gate-timeouts.$$
SKIP_FILE=$PWD/.spike/gate-skip.$$
: >"$TMO_FILE"
: >"$SKIP_FILE"
trap 'rm -f "$TMO_FILE" "$SKIP_FILE" "${RUNNING:-}" "${RUNNING:+$RUNNING.tmp}"' EXIT

# The tracked files as the gate found them: one line for each that differs from HEAD, its content's hash
# and its name, then git's own status. A step that writes a tracked file is a second definition of it,
# and leaves a tree that is not the commit (#6664: the lock files). Compared, not required clean: the
# author's own edits are not the gate's doing.
tree_state() {
	git diff HEAD --name-only --no-renames | while IFS= read -r f; do
		printf '%s\t%s\n' "$(git hash-object -- "$f" 2>/dev/null || echo gone)" "$f"
	done || return 1
	git status --porcelain --untracked-files=no --no-renames | sed 's/^\(..\) /\1\t/'
}
tree_unchanged() {
	local now
	now=$(tree_state) || return 1
	[ "$now" = "$TREE0" ] && return 0
	echo "gate: a step changed tracked files (commit what it wrote, or stop it writing them):"
	# The lines only one side has; their last field is the file.
	sort <(printf '%s\n' "$TREE0" | grep .) <(printf '%s\n' "$now" | grep .) | uniq -u |
		cut -f2- | sort -u | sed 's/^/gate: changed /'
	return 1
}
TREE0=$(tree_state) || TREE0="unreadable"

t_start=$SECONDS
CUR_STEP=""
CUR_PID=""
J=()
[ -z "${GX_JOBS:-}" ] || J=(-j "$GX_JOBS")

# verdict TEXT: the verdict goes to GITHUB_OUTPUT for the verdict job.
verdict() {
	[ -z "${GITHUB_OUTPUT:-}" ] || {
		echo "verdict=$1"
		[ -z "$SHARD_I" ] || echo "v$SHARD_I=$1"
	} >>"$GITHUB_OUTPUT"
}

fail() {
	echo "gate: total $((SECONDS - t_start))s"
	echo "gate: FAIL $1"
	verdict "FAIL $1"
	exit 1
}

on_term() {
	# Read before the step is stopped, which ends the tests.
	local running=""
	[ "$CUR_STEP" != bazel-test ] || running=$(cat "${RUNNING:-}" 2>/dev/null)
	if [ -n "$CUR_PID" ]; then
		pkill -TERM -P "$CUR_PID" 2>/dev/null
		kill -TERM "$CUR_PID" 2>/dev/null
		wait "$CUR_PID" 2>/dev/null
	fi
	[ ${#LANE_PIDS[@]} -eq 0 ] || lanes_stop
	local what="${GROUP:-pull request set} deadline (in step ${CUR_STEP:-none})"
	if [ -n "$running" ]; then
		what="${GROUP:-pull request set} deadline (in step $CUR_STEP; running: $running)"
		[ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "- timed out; still running: $running" >>"$GITHUB_STEP_SUMMARY"
	elif [ "$CUR_STEP" = bazel-test ]; then
		what="${GROUP:-pull request set} deadline (in step bazel-test; no test running: still building)"
	fi
	echo
	echo "gate: total $((SECONDS - t_start))s"
	echo "gate: TIMEOUT $what"
	verdict "TIMEOUT $what"
	exit 124
}
trap on_term TERM

# The policy checks (owner-ok, lanes, benched, the ratchet and its baseline; tracker A3) run from the
# base commit's copy, so a pull request that edits one is judged by the check it replaces, and its new
# check runs only once it has merged. policy_tree builds .spike/policy-base/<base sha>/: this checkout,
# entry by entry as symlinks, except tools/ci/ and tools/static/, which are the base's (git archive), so
# a check that finds the repository from its own path reads this tree's crates and the base's checks.
# `policy CMD...` runs CMD with its tools/ci/ or tools/static/ path arguments moved into that tree.
# No base (a full run on main) runs this tree's copies; a base that does not resolve fails, closed.
POLICY=""
policy_tree() {
	local sha dir tmp e n have
	POLICY=$PWD
	if [ -z "$BASE" ]; then
		echo "policy: no base; the policy checks run from this tree"
		return 0
	fi
	if ! sha=$(git rev-parse --verify -q "$BASE^{commit}"); then
		echo "policy: cannot resolve the base $BASE: the policy checks cannot run from it"
		return 1
	fi
	have=$(git ls-tree --name-only "$sha" tools/ci tools/static) || return 1
	if [ -z "$have" ]; then
		echo "policy: the base ${sha:0:9} has no tools/ci or tools/static; the policy checks run from this tree"
		return 0
	fi
	dir=$PWD/.spike/policy-base/$sha
	if [ ! -e "$dir/.done" ]; then
		tmp=$dir.tmp.$$
		rm -rf "$tmp"
		mkdir -p "$tmp/tools" || return 1
		# shellcheck disable=SC2086 # $have: the base's top-level tools entries, one per word
		git archive "$sha" $have | tar -x -C "$tmp" || return 1
		for e in "$PWD"/* "$PWD"/.[!.]*; do
			n=${e##*/}
			case $n in tools | .spike | '*' | '.[!.]*') continue ;; esac
			ln -s "$e" "$tmp/$n" || return 1
		done
		for e in "$PWD"/tools/*; do
			n=${e##*/}
			[ -e "$tmp/tools/$n" ] || ln -s "$e" "$tmp/tools/$n" || return 1
		done
		: >"$tmp/.done"
		rm -rf "$dir"
		mv -T "$tmp" "$dir" 2>/dev/null || rm -rf "$tmp"
	fi
	POLICY=$dir
	echo "policy: tools/ci and tools/static from the base ${sha:0:9} ($POLICY)"
	git diff --quiet "$sha" HEAD -- tools/ci tools/static 2>/dev/null ||
		echo "policy: this change edits tools/ci or tools/static: the base's checks judge it; its own run once it merges"
}

policy() {
	local a out=()
	for a in "$@"; do
		case $a in
		tools/ci/* | tools/static/*) out+=("${POLICY:?policy_tree first}/$a") ;;
		*) out+=("$a") ;;
		esac
	done
	"${out[@]}"
}

# Fetch, put on PATH, check: every later python3, node and npm is the manifest's.
toolchain_pin() {
	tools/toolchain.sh fetch && eval "$(tools/toolchain.sh env)" && tools/toolchain.sh check
}

# rust-toolchain.toml's Rust (Cargo steps, generator compile test) must be MODULE.bazel's;
# installs it on a runner that lacks it, so no step depends on a box's rustup default.
toolchain() {
	local want have
	want=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
	have=$(sed -n 's/.*versions = \["\([^"]*\)"\].*/\1/p' MODULE.bazel)
	if [ -z "$want" ] || [ "$want" != "$have" ]; then
		echo "rust-toolchain.toml has '$want', MODULE.bazel has '$have'"
		return 1
	fi
	# x86_64-unknown-none has no std: the `no-std` step builds the core crates for it.
	# Installed already (the common case): no rustup network call.
	if ! rustup toolchain list | grep -q "^$want-" ||
		[ "$(rustup component list --installed --toolchain "$want" | grep -cE '^(clippy|rustfmt)-|^rust-std-x86_64-unknown-none$')" != 3 ]; then
		rustup toolchain install "$want" --profile minimal --component clippy,rustfmt \
			--target x86_64-unknown-none --no-self-update >/dev/null || return 1
	fi
	rustc --version
}

# The report-only red-first run, capped at 60 s: it builds the tree with the production change taken out,
# which alone could take minutes of a pull request's job. Cut short, it says so and passes; any other failure
# stays one. It is stopped with TERM,
# on which redfirst.py removes its scratch worktree.
red_first_capped() {
	local rc=0
	timeout --signal=TERM --kill-after=10 60 "$@" || rc=$?
	case $rc in
	124 | 137)
		echo "red-first: CUT SHORT after 60 s (report only): its notes on this change are incomplete"
		return 0
		;;
	esac
	return "$rc"
}

# [TIER=ratchet] [FG=1] step NAME CMD...: runs CMD, prints its tier and time. A timeout (exit 124,
# or 137 or 143: killed) is recorded in TIMEOUTS (CMD may record the tests itself, one per line in
# $TMO_FILE) and in the job summary, and the gate goes on; any other failure prints the verdict and
# exits. CMD runs in the background so a TERM reaches the trap at once; FG=1 keeps it in this shell
# (the step sets PATH).
TIMEOUTS=()
step() {
	local name=$1 t0 rc n new=()
	shift
	n=$(wc -l <"$TMO_FILE")
	echo "== $name [tier: ${TIER:-hard}]"
	CUR_STEP=$name
	t0=$SECONDS
	if [ -n "$LANE_STATUS" ]; then
		# The lane's running step: the file exists exactly while CMD runs (lanes_stop reads it).
		echo "$name" >"${LANE_STATUS%.status}.cur"
		"$@"
		rc=$?
		rm -f "${LANE_STATUS%.status}.cur"
	elif [ "${FG:-}" = 1 ]; then
		"$@"
		rc=$?
	else
		"$@" &
		CUR_PID=$!
		wait "$CUR_PID"
		rc=$?
		CUR_PID=""
	fi
	echo "== $name: rc=$rc $((SECONDS - t0))s"
	case $rc in
	0) ;;
	124 | 137 | 143)
		mapfile -t new < <(tail -n +$((n + 1)) "$TMO_FILE")
		[ "${#new[@]}" -gt 0 ] || new=("$name")
		echo "== $name: TIMEOUT; the gate goes on, and any other failure still fails it"
		if [ -n "$LANE_STATUS" ]; then
			printf 'timeout %s\n' "${new[@]}" >>"$LANE_STATUS"
		else
			TIMEOUTS+=("${new[@]}")
			[ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf -- '- timed out: %s\n' "${new[@]}" >>"$GITHUB_STEP_SUMMARY"
		fi
		;;
	*)
		if [ -n "$LANE_STATUS" ]; then
			echo "fail $name" >>"$LANE_STATUS"
			exit 1
		fi
		fail "$name"
		;;
	esac
}

# lanes FN...: runs each FN, a lane of steps one after another, at the same time as the others. Each
# lane's output goes to its own file and is printed after all lanes end, lane by lane in the order
# given, so every step's log stays whole and in order. Inside a lane `step` runs in the foreground and
# a failed step ends its lane (the others run to their end); then the first failed step, in lane order,
# fails the gate (`gate: FAIL <step>`), and a timed-out step goes on as with `step`. Lanes must not
# share a Cargo target directory (Cargo's lock would serialise them) or a scratch path.
# On the gate's deadline the trap stops every lane, prints their output so far and names the steps
# that were running.
LANE_STATUS=""
LANE_DIR=$PWD/.spike/gate-lanes.$$
LANE_PIDS=()
LANE_NAMES=()
lanes() {
	local lane pid kind name first="" t0=$SECONDS
	rm -rf "$LANE_DIR"
	mkdir -p "$LANE_DIR" || fail lanes
	LANE_NAMES=("$@")
	CUR_STEP="lanes $*"
	for lane in "$@"; do
		(
			LANE_STATUS=$LANE_DIR/$lane.status
			"$lane"
		) >"$LANE_DIR/$lane.log" 2>&1 &
		LANE_PIDS+=("$!")
	done
	for pid in "${LANE_PIDS[@]}"; do
		wait "$pid"
	done
	LANE_PIDS=()
	lanes_print
	for lane in "$@"; do
		[ -s "$LANE_DIR/$lane.status" ] || continue
		while read -r kind name; do
			case $kind in
			timeout)
				TIMEOUTS+=("$name")
				[ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf -- '- timed out: %s\n' "$name" >>"$GITHUB_STEP_SUMMARY"
				;;
			fail) [ -n "$first" ] || first=$name ;;
			esac
		done <"$LANE_DIR/$lane.status"
	done
	rm -rf "$LANE_DIR"
	echo "== lanes ${*}: $((SECONDS - t0))s"
	[ -z "$first" ] || fail "$first"
}

lanes_print() {
	local lane
	for lane in "${LANE_NAMES[@]}"; do
		echo "==== lane $lane"
		cat "$LANE_DIR/$lane.log" 2>/dev/null
	done
}

# The deadline inside lanes: name the running steps in CUR_STEP, then stop each lane and what it runs,
# and print the lanes' output. The names are read before any signal: a step killed first would let its
# lane print its rc and go on. Each lane shell is stopped before its children (listed first), so it
# cannot start its next step.
lanes_stop() {
	local pid lane name kids=() running=()
	for lane in "${LANE_NAMES[@]}"; do
		name=$(cat "$LANE_DIR/$lane.cur" 2>/dev/null) && [ -n "$name" ] && running+=("$name")
	done
	for pid in "${LANE_PIDS[@]}"; do
		mapfile -t -O "${#kids[@]}" kids < <(pgrep -P "$pid")
	done
	kill -TERM "${LANE_PIDS[@]}" 2>/dev/null
	[ ${#kids[@]} -eq 0 ] || kill -TERM "${kids[@]}" 2>/dev/null
	for pid in "${LANE_PIDS[@]}"; do
		wait "$pid" 2>/dev/null
	done
	LANE_PIDS=()
	lanes_print
	[ ${#running[@]} -eq 0 ] || CUR_STEP=$(IFS=,; echo "${running[*]}")
	rm -rf "$LANE_DIR"
}

# toolstep NAME CMD...: a step that tests only tools/, ops/ or .github/ code. A pull request run
# that touches none of those skips it (orch-tests alone was 93 s of 121 s in static on an unrelated
# diff); the merge group always runs it.
toolstep() {
	if [ "$GATE_MODE" = pr ] && [ -z "$(git diff --name-only "$BASE"...HEAD -- tools ops .github 2>/dev/null)" ]; then
		echo "== $1: skipped (pull request, no tools/, ops/ or .github/ change)"
		return 0
	fi
	step "$@"
}

# sitestep NAME CMD...: a step that checks the docs site (tools/site/build.py). A pull request run
# runs it when the diff since BASE touches docs/, tools/site/, tools/spike/site.py or the bench page
# modules tools/site/build.py loads (or when the diff cannot be read); the merge group always runs it.
sitestep() {
	if [ "$GATE_MODE" = pr ]; then
		local files
		if files=$(git diff --name-only --no-renames "$BASE" HEAD 2>/dev/null) &&
			! grep -qE '^(docs/|tools/site/|tools/spike/site\.py$|tools/bench/(page|charts|manifest|notes|scaling_page|speed_sections)\.py$)' <<<"$files"; then
			echo "== $1: skipped (pull request, no docs/ or tools/site/ change)"
			return 0
		fi
	fi
	step "$@"
}

# The docs-site build check (tools/site/build.py --check), matching .github/workflows/pages.yml.
# Uses the active python3 when markdown is already importable, else a cached --target dir under
# $GX_TOOLS, else /usr/lib/python3/dist-packages when it holds the exact version pinned in
# tools/site/requirements.txt (no network), else installs once into $GX_TOOLS with
# --require-hashes --no-deps.
docs_site() {
	local want key dir tmp py_path=""
	want=$(sed -n 's/^markdown==\([^ \\]*\).*/\1/p' tools/site/requirements.txt)
	if ! python3 -c "import markdown" 2>/dev/null; then
		key=$({
			cat tools/site/requirements.txt
			python3 --version
		} | sha256sum | cut -c1-16)
		dir="$GX_TOOLS/site-py-$key"
		if [ -d "$dir/markdown" ]; then
			py_path=$dir
		elif [ -n "$want" ] && [ -d /usr/lib/python3/dist-packages/markdown ] &&
			[ "$(PYTHONPATH=/usr/lib/python3/dist-packages python3 -c 'import markdown; print(markdown.__version__)' 2>/dev/null)" = "$want" ]; then
			py_path=/usr/lib/python3/dist-packages
		else
			mkdir -p "$GX_TOOLS" || return 1
			tmp=$(mktemp -d "$GX_TOOLS/.site-py-$key.XXXXXX") || return 1
			if python3 -m pip install --quiet --require-hashes --no-deps --target "$tmp" -r tools/site/requirements.txt; then
				if ! mv -T "$tmp" "$dir" 2>/dev/null && [ ! -d "$dir/markdown" ]; then
					rm -rf "$tmp"
					return 1
				fi
				rm -rf "$tmp"
				py_path=$dir
			else
				rm -rf "$tmp"
				if [ "${CI:-}" != true ]; then
					echo "gate: SKIP docs-site: markdown ${want:-pinned} unavailable offline (CI fails here)"
					return 0
				fi
				return 1
			fi
		fi
	fi
	if [ -n "$py_path" ]; then
		PYTHONPATH="$py_path${PYTHONPATH:+:$PYTHONPATH}" python3 tools/site/build.py --check
	else
		python3 tools/site/build.py --check
	fi
}

# The reference client at its pin with the overlay (tools/web/client.sh all: type check, lint,
# unit tests in the Chromium it installs, bundle) on the pinned Node. A pass is remembered in the
# tools cache under a key of everything it reads, so an unchanged client costs nothing. client.sh
# exits 3 when a download failed: a failure under CI=true, a loud skip locally.
web_client() {
	local key rc
	key=$({
		sed -n '/^\[gorge\]$/,/^\[/p' tools/spike/pins.toml
		find deploy/client tools/web/client.sh -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
		node --version
	} | sha256sum | cut -c1-16)
	if [ -e "$GX_TOOLS/client-$key.ok" ]; then
		echo "web-client: cached $key"
		return 0
	fi
	tools/web/client.sh .spike/web-client all
	rc=$?
	if [ "$rc" -eq 3 ] && [ "${CI:-}" != true ]; then
		echo "gate: SKIP web-client: a download failed (CI fails here)"
		return 0
	fi
	[ "$rc" -eq 0 ] || return "$rc"
	touch "$GX_TOOLS/client-$key.ok"
}

# The landing helpers' tests (tools/orch/tests/test_orch.py, which also runs tools/orch/test_preflight.py),
# stamped like web_client: a pass is remembered in the tools cache under a key of everything they
# read, so an unchanged tools/orch costs nothing (51 s median in a merge group's static job). The
# inputs: every file under tools/orch (scripts, tests, fixtures), the files test_preflight.py copies
# into its synthetic repository (tools/ci/{lanes,scope,pins}.py, tools/bench/paths.py), and the
# interpreters they run (python3, bash, git). Byte-compiled caches are not inputs.
orch_tests() {
	local key
	key=$({
		echo orch-tests-v1
		find tools/orch tools/ci/lanes.py tools/ci/scope.py tools/ci/pins.py tools/bench/paths.py \
			-name __pycache__ -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
		python3 --version
		bash --version | head -n1
		git --version
	} | sha256sum | cut -c1-16)
	if [ -e "$GX_TOOLS/orch-tests-$key.ok" ]; then
		echo "orch-tests: cached $key"
		return 0
	fi
	python3 -m unittest tools/orch/tests/test_orch.py || return
	mkdir -p "$GX_TOOLS" && touch "$GX_TOOLS/orch-tests-$key.ok"
}

# The card-data tests (census floors, real-card games and sessions) read the pinned release
# through the `@oracle_grammar` repository rule (tools/build/oracle.bzl), which finds the release
# through GX_ORACLE_DIR, else the fetch cache, and fails the build when a
# pinned file's SHA-256 disagrees; each test then gets a read-only runfiles symlink, so its cache
# key holds the data. Both variables are read by the rule, not the test, hence --repo_env. With
# the release linked a missing or broken file fails the step; without it the rule finds the cache
# itself, or the data tests skip (said out loud), and the step fails under CI=true.
# Bazel's exit 3 is failed tests; when every one of them timed out (the build events say), the
# tests go into the timeout list and the step is a timeout, not a failure. TARGETS are the
# patterns of this shard; GX_JOBS is the runner's core budget.
BEP=$PWD/.spike/bazel-test.bep.json
# The tests running now, kept by tools/ci/running.py while Bazel runs: on_term names them.
RUNNING=$PWD/.spike/bazel-running.$$
TARGETS=()
bazel_test() {
	local dir args=(test "--build_event_json_file=$BEP") rc t
	if dir=$(realpath -e .cards/oracle-grammar 2>/dev/null); then
		args+=("--repo_env=GX_ORACLE_DIR=$dir" --repo_env=GX_ORACLE_REQUIRE=1)
	elif [ "${CI:-}" = true ]; then
		echo "gate: .cards/oracle-grammar is not linked (tools/cards/fetch.sh links it): the card-data tests would skip"
		return 1
	else
		echo "gate: SKIP card-data tests: .cards/oracle-grammar is not linked (tools/cards/fetch.sh)"
	fi
	[ -z "${GX_JOBS:-}" ] || args+=("--jobs=$GX_JOBS" "--local_test_jobs=$GX_JOBS")
	args+=(-- "${TARGETS[@]}")
	python3 -I tools/ci/running.py watch "$RUNNING" "$PWD" >/dev/null 2>&1 &
	local watcher=$!
	.bin/bazelisk "${args[@]}"
	rc=$?
	kill "$watcher" 2>/dev/null
	wait "$watcher" 2>/dev/null
	rm -f "$RUNNING" "$RUNNING.tmp"
	if [ "$rc" -eq 3 ] && t=$(python3 tools/static/test_times.py --timed-out "$BEP"); then
		read -ra t <<<"$t"
		printf '%s\n' "${t[@]}" >>"$TMO_FILE"
		return 124
	fi
	return "$rc"
}

# The Bazel patterns of this shard into TARGETS. With --pr the crates the diff since BASE touches
# and the crates that depend on them, but not those that only play the engine (scope.py PLAYERS: main's
# 2-hourly run has them), unless the diff touches the gate's own machinery (then the whole list, said out loud).
test_targets() {
	local spec=${SHARD:-1/1} files="" n=0 pat=$PWD/.spike/test-patterns.$$ out
	if [ "$PR" = 1 ]; then
		if ! files=$(git diff --name-only --no-renames "$BASE" HEAD); then
			echo "gate: cannot read the diff since $BASE: running the full test list"
			PR_FULL=1
		elif grep -qE '^(tools/gate\.sh|tools/ci/|\.github/workflows/gate\.yml|tools/static/test_times\.py)' <<<"$files"; then
			echo "gate: the diff touches the gate's own machinery: running the full test list"
			PR_FULL=1
		fi
		n=$(grep -c . <<<"$files")
		if [ "${PR_FULL:-0}" = 1 ]; then
			out=$(python3 tools/ci/shard.py test "$spec") || return 1
		else
			python3 tools/ci/scope.py --since "$BASE" --bazel-tests checked >"$pat" || return 1
			out=$(python3 tools/ci/shard.py test "$spec" --only "$pat") || return 1
			rm -f "$pat"
		fi
	else
		out=$(python3 tools/ci/shard.py test "$spec" --main) || return 1
		n=0
	fi
	mapfile -t TARGETS < <(grep . <<<"$out")
	if [ "${#TARGETS[@]}" -eq 0 ]; then
		SKIP_REASON="no crate changed in this shard ($n files in the diff)"
		echo "== bazel-test: SKIP (no crate changed: $n files)"
	fi
	return 0
}

# Instruction counts of this shard's gated rows against docs/hld/spec/bench-baseline.json
# (Callgrind, measured profile; tools/bench/regress.py). One-sided: a row over its tolerance fails,
# a cheaper row passes. With --base the shard passes without measuring when nothing the bench
# builds changed since BASE. Without valgrind it prints a loud skip locally and fails under CI=true.
# The baseline's gate.mode = "report" prints the table and passes.
BENCH_ROWS=""
bench_regress() {
	local out=$PWD/.spike/bench-regress.$$.out rc args=(--rows "$BENCH_ROWS")
	[ -z "$BASE" ] || args+=(--changed-since "$BASE")
	python3 tools/bench/regress.py "${args[@]}" 2>&1 | tee "$out"
	rc=${PIPESTATUS[0]}
	grep -m1 '^bench-regress: SKIP (' "$out" | sed 's/^bench-regress: SKIP //' >"$SKIP_FILE"
	rm -f "$out"
	return "$rc"
}

# static runs as lanes (`lanes`): the steps are Python suites and quick checks, each with its own
# scratch paths; one lane per family. static-tools runs first, alone: shell, python and the lint
# group use the pinned tools it fetches.
group_static() {
	FG=1 step policy-base policy_tree
	step static-tools tools/static/tools.sh gate
	lanes static_pages static_orch static_runner static_ci static_ci_more static_site static_checks
}

static_pages() {
	step spike-check python3 tools/spike/check.py
	step layout-check python3 tools/spike/layout.py --check
	step roadmap python3 tools/site/roadmap.py --check
	# The analytics page and charts match docs/hld/spec/analytics.json (tools/analytics).
	step analytics python3 tools/analytics/analytics.py --check
	step analytics-tests python3 -m unittest tools/analytics/test_analytics.py
	step proving-tests python3 -m unittest tools/analytics/test_proving.py
	# The coverage page and charts match docs/hld/spec/coverage.json (tools/coverage).
	step coverage-page python3 tools/coverage/coverage.py --check
	step coverage-tests python3 -m unittest tools/coverage/test_*.py
	# The demo image's files agree with the sources they name (no Docker needed).
	step docker-image python3 -m unittest tools/docker/test_image.py
	# Generated bench pages and article figures match their JSON (the site build refuses otherwise).
	step bench-pages python3 tools/bench/page.py --check
	# The bench regression gate's comparison logic, on fixture JSON (no valgrind, no cargo).
	step bench-regress-tests python3 -m unittest tools/bench/test_regress.py tools/bench/test_merge.py tools/bench/test_due.py
	# The chart code that draws every bench, blog and analytics figure (a 0 label, label spacing, colours, view box, tick order).
	step chart-tests python3 -m unittest tools/bench/test_charts.py
	step bench-more-tests python3 -m unittest tools/bench/test_gameprof.py tools/bench/test_heap.py tools/bench/test_policy_cost.py tools/bench/test_slope.py tools/bench/test_startup.py
	step gen-tests python3 -m unittest tools/gen/test_gen.py
	step cards-schema-tests python3 -m unittest tools/cards/test_schema.py
	step cards-origin-tests python3 -m unittest tools/cards/test_origin.py
	step decks-tests python3 -m unittest tools/decks/test_subs.py
	step spike-freeze-tests python3 -m unittest tools/spike/test_freeze_check.py
}

static_orch() {
	# The landing helpers (tools/orch) and the report script, on fixtures with stubbed git, gh and cargo (no network).
	toolstep orch-tests orch_tests
	toolstep handoff-issue-tests python3 -m unittest tools/orch/tests/test_handoff_issues.py
	toolstep report-tests python3 -m unittest tools/static/test_report.py
	step toolchain-tests python3 -m unittest tools/static/test_toolchain.py
}

static_runner() {
	# The CI worker script (ops/runner), on a fake box with faked gh and ssh.
	toolstep runner-tests python3 -m unittest ops/runner/test_worker.py
	step parity-tests python3 -m unittest tools/xengine/parity/test_parity.py tools/xengine/parity/test_parity_run.py
}

static_ci() {
	# The re-run decision for a gate run killed without a verdict or timed out (.github/workflows/retry.yml).
	step retry-tests python3 -m unittest tools/ci/test_retry.py
	# The slow-test check of the test group (tools/static/test_times.py --strict on a pull request).
	step test-times-tests python3 -m unittest tools/static/test_test_times.py
	# The issue lifecycle script (.github/workflows/issues.yml), on fake events and a fake API.
	step issue-state-tests python3 -m unittest tools/ci/test_issue_state.py
	# Lane claims (tools/ci/lanes.toml): a pull request outside a lane may not edit the lane's paths.
	# lanes, owner-ok and benched run from the base's copy (policy_tree, above).
	[ "$PR" != 1 ] || step lanes policy python3 tools/ci/lanes.py --base "$BASE"
	step lanes-tests python3 -m unittest tools/ci/test_lanes.py
	# A protected path (AGENTS.md) lands only with the owner's sign-off, the label owner-ok. It reads the
	# pull requests themselves: on a pull request its own, in a merge group every entry of the group.
	step owner-ok policy python3 tools/ci/owner_ok.py --base "$BASE"
	step owner-ok-tests python3 -m unittest tools/ci/test_owner_ok.py
	# Says when a pull request touches what the gated bench rows read. It only reports (#3457): no pull request
	# is measured; main's bench runs three times a day (gaussian-ops D-BENCH-3X-1221). Pull request set only.
	[ "$PR" != 1 ] || TIER=report step benched policy python3 tools/ci/benched.py --base "$BASE"
	step benched-tests python3 -m unittest tools/ci/test_benched.py
	# The queue's scope, intersection, shard and verdict logic (tools/ci), and the group script's deadline.
	[ "$PR" != 1 ] || step pins python3 tools/ci/pins.py --base "$BASE"
	# --strict only for the explicit hard tier: any other value, "report" included, never blocks.
	local rf_strict=() rf_cap=(red_first_capped)
	[ "${GX_RED_FIRST_TIER:-}" != hard ] || { rf_strict=(--strict) rf_cap=(); }
	[ "$PR" != 1 ] || TIER=${GX_RED_FIRST_TIER:-report} step red-first "${rf_cap[@]}" python3 -I tools/ci/redfirst.py --base "$BASE" "${rf_strict[@]}"
	step pins-tests python3 -m unittest tools/ci/test_pins.py tools/ci/test_pins_open.py
	# The workflow files' structure (pins.yml, pages.yml, the plan job of gate.yml).
	step workflows-tests python3 -m unittest tools/ci/test_workflows.py
	# The auto-rebase script is retired (D29) and its workflows are gone: its test stays until the script goes.
	step autorebase-tests python3 -m unittest tools/ci/test_autorebase.py
	step ci-tests python3 -m unittest tools/ci/test_scope.py tools/ci/test_intersect.py tools/ci/test_shard.py tools/ci/test_verdict.py tools/ci/test_passed.py tools/ci/test_gate.py tools/ci/test_running.py tools/ci/test_coverage_split.py
}

static_ci_more() {
	# A pipeline change lands alone in its merge group (the plan job of gate.yml), on a fake API.
	step solo-tests python3 -m unittest tools/ci/test_solo.py tools/ci/test_group_base.py
	# Python suites that had no step (#1576). Same-named files (test_workflows) get separate steps:
	# unittest loads each by its file name, so two in one run would shadow each other.
	# tools/ci/test_workflows.py runs in workflows-tests, and tools/orch/test_preflight.py inside the
	# stamped orch-tests step (test_orch.py runs it), so neither has a step of its own here.
	step ci-more-tests python3 -m unittest tools/ci/test_queue.py tools/ci/test_queue_stats.py tools/ci/test_redfirst.py
	step static-workflows-tests python3 -m unittest tools/static/test_workflows.py
}

static_site() {
	# Docs-site build check (tools/site/build.py --check): matches pages.yml (links, anchors, tables, nav, folds, headings, bench/manifest counts).
	sitestep docs-site docs_site
	step site-tests python3 -m unittest tools/site/test_nav.py tools/site/test_waves.py tools/site/test_build.py tools/site/test_roadmap_live.py tools/site/test_roadmap_sources.py
	step web-client web_client
}

static_checks() {
	# Static checks (tools/static/): the quick text and policy checks on the pinned tools.
	step shell tools/static/check.sh shell
	# py_compile and undefined names are hard; unused imports are a ratchet.
	step python python3 tools/static/pycheck.py
	step workflows python3 tools/static/workflows.py
	# The clutter counts (rule 94a): a change that raises one fails; a full run on main (no base) prints them.
	step one-source python3 tools/static/onesource.py --base "$BASE"
	step no-alloc tools/static/no_alloc.sh
	# Engine points: every on(..) site has its POINTS row, names are literals, `with` callers are pinned
	# (docs/hld/16-scenarios.md "Engine points").
	step mutant-points python3 tools/static/mutant_points.py
	step mutant-points-tests python3 -m unittest tools/static/test_mutant_points.py
	# Every other tools/ and ops/ test_*.py that no step above names runs here, so a new test file
	# needs no edit to this script (#2681; tools/static/pytests.py). Its own tests:
	step pytests-tests python3 -m unittest tools/static/test_pytests.py
	step pytests python3 tools/static/pytests.py
	step deny tools/static/check.sh deny
	# A test that reads the shared lowered table says so in its crate's BUILD (`census_data`),
	# or the Bazel data test has no table to hand it. //tools/build:census_data_test runs only
	# when a diff reaches it, so #2016 (a new gx-front/tests/copy_of.rs) merged without the
	# listing and main went red; this runs on every pull request and takes under a second.
	step census-data python3 tools/build/tests/census_data_test.py
	# One test binary per crate's integration tests: no rust_test outside tools/build/tests.bzl,
	# no Cargo test entry point but tests/main.rs, which names every tests/*.rs (1,421 Bazel and
	# 1,367 Cargo test binaries before, one per file).
	step test-binaries python3 tools/static/test_binaries.py
	step test-binaries-tests python3 -m unittest tools/static/test_test_binaries.py
	# Net-new logic line budget (report) and 50-token Rust clone gate (report until its false-positive rate is known) over the pull request diff (#3876).
	[ "$PR" != 1 ] || TIER=report step diffbudget python3 tools/static/diffbudget.py --base "$BASE"
	step diffbudget-tests python3 -m unittest tools/static/test_diffbudget.py
	[ "$PR" != 1 ] || TIER=report step clones python3 tools/static/clones.py --report --base "$BASE"
	step clones-tests python3 -m unittest tools/static/test_clones.py
	# A pull request that removes or replaces an [expect] fact of an existing scenario names the rule and why (HEALTH T1, #5219).
	step expect-guard-tests python3 -m unittest tools/static/test_expect_guard.py
	[ "$PR" != 1 ] || step expect-guard python3 tools/static/expect_guard.py --base "$BASE"
}

# lint runs as lanes (`lanes`), one per Cargo target directory: target/ (clippy, install-check,
# doctests), target/lint-jemalloc (gx-alloc with jemalloc), target/static (ratchet, no-std) and the
# fixtures' own directories. static-tools runs first, alone: ratchet and static-fixtures use its tools.
group_lint() {
	# The pinned static tools (.bin/shellcheck and the cargo tools): static-fixtures and ratchet use
	# them, and a clean checkout in this job has not fetched them yet.
	step static-tools tools/static/tools.sh gate
	FG=1 step policy-base policy_tree
	lanes lint_clippy lint_jemalloc lint_static lint_fixtures
}

lint_clippy() {
	step clippy cargo clippy "${J[@]}" --workspace --all-targets -- -D warnings
	# Every crates/*/{tests,benches}/*.rs starts with gx_alloc::install!() (tests/main.rs with
	# install!(root)); the scan needs the source tree, which a Bazel test sandbox lacks, so it
	# runs here.
	step install-check cargo test "${J[@]}" -q -p gx-alloc --test tests install::
	# Every crate's doctests pass.
	step doctests tools/static/check.sh doctests
}

lint_jemalloc() {
	# gx-alloc's binaries' build (the checking allocator over jemalloc arenas), in its own target
	# directory so it runs beside the workspace clippy.
	step clippy-jemalloc cargo clippy "${J[@]}" -p gx-alloc --all-targets --features jemalloc --target-dir target/lint-jemalloc -- -D warnings
}

lint_static() {
	# Complexity, panic freedom in core, file length, unused deps (clippy.toml thresholds).
	# The base's ratchet and baseline (policy_tree) over this tree's code and target directory.
	TIER=ratchet step ratchet policy python3 tools/static/ratchet.py --root "$PWD" \
		--baseline tools/static/baseline/ratchet.txt --target-dir "$PWD/target/static"
	# Free opcodes, listened kinds, internal kinds and count bits with weeks left (engine headroom; the hard
	# floors are gx-prog's and gx-state's headroom tests). Report only: it warns, never fails.
	TIER=report step engine-headroom python3 -I tools/static/engine_headroom.py --report
	# The core crates build for a target without std.
	step no-std tools/static/check.sh no-std
}

lint_fixtures() {
	# clippy.toml's disallowed-types rejects a HashMap in a core-crate fixture.
	step lint-fixture crates/gx-alloc/lint/check.sh
	step fmt cargo fmt --check
	# No hand-copied card-type bit constant in crates/*/tests or benches (import gx_compile::layout::types).
	step typebits python3 tools/static/typebits.py
	step typebits-tests python3 -m unittest tools/static/test_typebits.py
	# Every test source, and every data file it reads, is in its Bazel target's srcs/data
	# (gx_tests' lists; #1969 and #2011 failed only in the Bazel shard). Cargo cannot see them.
	step bazel-test-data python3 tools/static/bazel_test_data.py
	step bazel-test-data-tests python3 -m unittest tools/static/test_bazel_test_data.py
	# Each hard and ratchet static check fails its fixture (tools/static/fixtures/).
	step static-fixtures tools/static/fixtures.sh
}

group_test() {
	CUR_STEP=test-targets
	test_targets || fail test-targets
	[ -z "${SKIP_REASON:-}" ] || return 0
	step bazel-test bazel_test
	# Timed-out tests, then slow tests from this run's build events: a test over 60% of its Bazel
	# timeout fails the pull request check (tools/static/baseline/test-times-waivers.txt waives one
	# up to a ceiling); the merge group only reports it.
	if [ "$PR" = 1 ]; then
		step test-times python3 tools/static/test_times.py --strict "$BEP"
	else
		TIER=report step test-times python3 tools/static/test_times.py "$BEP"
	fi
}

group_bench() {
	# GX_BENCH=off: the 2-hourly full run on main leaves the bench out; it runs three times a day in the pins
	# workflow, dispatched by opsd (gaussian-ops D-BENCH-3X-1221), and on a hand run with `-f bench=true`.
	if [ "${GX_BENCH:-on}" = off ]; then
		SKIP_REASON="bench off in this run (GX_BENCH=off): the pins workflow measures it three times a day"
		return 0
	fi
	CUR_STEP=bench-rows
	BENCH_ROWS=$(python3 tools/ci/shard.py bench "${SHARD:-1/1}") || fail bench-rows
	if [ -z "$BENCH_ROWS" ]; then
		SKIP_REASON="no gated row in this shard"
		return 0
	fi
	step bench-regress bench_regress
	# No engine point name survives in the release binary the bench just measured (a missing binary is a SKIP).
	step mutant-points-release python3 tools/static/mutant_points.py --release-binary target/measured/gx-bench
	[ ! -s "$SKIP_FILE" ] || SKIP_REASON=$(cat "$SKIP_FILE")
}

# A test or a stand-in for the steps: GATE_STEPS_FILE redefines group_* and skips the toolchain.
# shellcheck disable=SC1090
[ -z "${GATE_STEPS_FILE:-}" ] || . "$GATE_STEPS_FILE"

if [ -z "${GATE_STEPS_FILE:-}" ]; then
	FG=1 step toolchain-pin toolchain_pin
	step toolchain toolchain
fi
SKIPS=()
for g in "${RUN[@]}"; do
	SKIP_REASON=""
	"group_$g"
	if [ -n "$SKIP_REASON" ]; then
		echo "gate: $g SKIP $SKIP_REASON"
		SKIPS+=("$SKIP_REASON")
	fi
done
step tree-unchanged tree_unchanged
echo "gate: total $((SECONDS - t_start))s"
if [ ${#TIMEOUTS[@]} -gt 0 ]; then
	echo "gate: TIMEOUT ${TIMEOUTS[*]}"
	verdict "TIMEOUT ${TIMEOUTS[*]}"
	exit 1
fi
if [ ${#RUN[@]} -eq 1 ] && [ ${#SKIPS[@]} -eq 1 ]; then
	echo "gate: SKIP ${SKIPS[0]}"
	verdict "SKIP ${SKIPS[0]}"
	exit 0
fi
echo "gate: PASS"
verdict PASS
