#!/usr/bin/env bash
# The gate: run before opening a PR; a PR merges only on a green gate (AGENTS.md).
# CI runs this same script (.github/workflows/gate.yml).
#
#   tools/gate.sh                    # every step, in order; stops at the first failure, not a timeout
#
# The last line is `gate: PASS`, `gate: FAIL <step>`, or `gate: TIMEOUT <steps or tests>` when
# every failure was a timeout; the exit status is 0 on PASS, 1 otherwise.
# The first step fetches the pinned Python, Node and bazelisk (tools/toolchain.toml) into the
# tools cache and puts them first on PATH; the static checks' tools are pinned too
# (tools/static/tools.sh). GATE_EVENT=pull_request (gate.yml) skips bench-regress: the merge
# queue runs it (five rows, Ir only, skipped when nothing benchmarked changed).
#
# Each step prints its tier: `hard` must pass; `ratchet` fails only on a violation
# not in its baseline (tools/static/baseline/); `report` never fails. Report-only checks
# (coverage, mutants) are not here: tools/static/report.sh, the `report` CI job.
set -uo pipefail

cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export GX_TOOLS=${GX_TOOLS:-$HOME/.cache/gaussian/tools}

fail() {
	echo "gate: FAIL $1"
	exit 1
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

# [TIER=ratchet] step NAME CMD...: runs CMD, prints its tier and time. A timeout (exit 124, or
# 137 or 143: killed) is recorded in TIMEOUTS (CMD may record the tests itself) and in the job
# summary, and the gate goes on; any other failure prints the verdict and exits.
TIMEOUTS=()
step() {
	local name=$1 t0 rc n=${#TIMEOUTS[@]}
	shift
	echo "== $name [tier: ${TIER:-hard}]"
	t0=$SECONDS
	"$@"
	rc=$?
	echo "== $name: rc=$rc $((SECONDS - t0))s"
	case $rc in
	0) ;;
	124 | 137 | 143)
		[ "${#TIMEOUTS[@]}" -gt "$n" ] || TIMEOUTS+=("$name")
		echo "== $name: TIMEOUT; the gate goes on, and any other failure still fails it"
		[ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf -- '- timed out: %s\n' "${TIMEOUTS[@]:$n}" >>"$GITHUB_STEP_SUMMARY"
		;;
	*) fail "$name" ;;
	esac
}

t_start=$SECONDS
step toolchain-pin toolchain_pin
step toolchain toolchain
step spike-check python3 tools/spike/check.py
step layout-check python3 tools/spike/layout.py --check
step roadmap python3 tools/site/roadmap.py --check
# The analytics page and charts match docs/hld/spec/analytics.json (tools/analytics).
step analytics python3 tools/analytics/analytics.py --check
step analytics-tests python3 -m unittest tools/analytics/test_analytics.py
# The demo image's files agree with the sources they name (no Docker needed).
step docker-image python3 -m unittest tools/docker/test_image.py
# Generated bench pages and article figures match their JSON (the site build refuses otherwise).
step bench-pages python3 tools/bench/page.py --check
# The bench regression gate's comparison logic, on fixture JSON (no valgrind, no cargo).
step bench-regress-tests python3 -m unittest tools/bench/test_regress.py
# The chart code that draws every bench, blog and analytics figure (a 0 label, label spacing, colours, view box, tick order).
step chart-tests python3 -m unittest tools/bench/test_charts.py
step gen-tests python3 -m unittest tools/gen/test_gen.py
# The landing helpers (tools/orch) and the report script, on fixtures with stubbed git, gh and cargo (no network).
step orch-tests python3 -m unittest tools/orch/tests/test_orch.py
step report-tests python3 -m unittest tools/static/test_report.py
# The CI worker script (ops/runner), on a fake box with faked gh and ssh.
step runner-tests python3 -m unittest ops/runner/test_worker.py
step toolchain-tests python3 -m unittest tools/static/test_toolchain.py
# The re-run decision for a gate run killed without a verdict or timed out (.github/workflows/retry.yml).
step retry-tests python3 -m unittest tools/ci/test_retry.py
step site-tests python3 -m unittest tools/site/test_nav.py
# Static checks (tools/static/): pinned tools, then the quick text and policy checks.
step static-tools tools/static/tools.sh gate
step shell tools/static/check.sh shell
# py_compile and undefined names are hard; unused imports are a ratchet.
step python python3 tools/static/pycheck.py
step workflows python3 tools/static/workflows.py
step no-alloc tools/static/no_alloc.sh
step deny tools/static/check.sh deny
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
step web-client web_client
# The card-data tests (census floors, real-card games and sessions) read the pinned release
# through GX_ORACLE_DIR, the only way a sandboxed test can find it. The gate names it here, so
# every host runs them the same way; with the release linked a missing or broken file fails
# the test. Without the link they skip locally (said out loud) and the step fails under CI=true.
# Bazel's exit 3 is failed tests; when every one of them timed out (the build events say), the
# tests go into TIMEOUTS and the step is a timeout, not a failure.
BEP=$PWD/.spike/bazel-test.bep.json
bazel_test() {
	local dir args=(test //... "--build_event_json_file=$BEP") rc t
	if dir=$(realpath -e .cards/oracle-grammar 2>/dev/null); then
		args+=("--test_env=GX_ORACLE_DIR=$dir" --test_env=GX_ORACLE_REQUIRE=1)
	elif [ "${CI:-}" = true ]; then
		echo "gate: .cards/oracle-grammar is not linked (tools/cards/fetch.sh links it): the card-data tests would skip"
		return 1
	else
		echo "gate: SKIP card-data tests: .cards/oracle-grammar is not linked (tools/cards/fetch.sh)"
	fi
	mkdir -p .spike && .bin/bazelisk "${args[@]}"
	rc=$?
	if [ "$rc" -eq 3 ] && t=$(python3 tools/static/test_times.py --timed-out "$BEP"); then
		read -ra t <<<"$t"
		TIMEOUTS+=("${t[@]}")
		return 124
	fi
	return "$rc"
}
step bazel-test bazel_test
# Timed-out tests, then tests over half their Bazel timeout (test XML); prints, never fails.
TIER=report step test-times python3 tools/static/test_times.py "$BEP"
step clippy cargo clippy --workspace --all-targets -- -D warnings
# gx-alloc's binaries' build (the checking allocator over jemalloc arenas).
step clippy-jemalloc cargo clippy -p gx-alloc --all-targets --features jemalloc -- -D warnings
# Every crates/*/{tests,benches}/*.rs starts with gx_alloc::install!(); the scan
# needs the source tree, which a Bazel test sandbox lacks, so it runs here.
step install-check cargo test -q -p gx-alloc --test install
# clippy.toml's disallowed-types rejects a HashMap in a core-crate fixture.
step lint-fixture crates/gx-alloc/lint/check.sh
step fmt cargo fmt --check
# The core crates build for a target without std; every crate's doctests pass.
step no-std tools/static/check.sh no-std
step doctests tools/static/check.sh doctests
# Complexity, panic freedom in core, file length, unused deps (clippy.toml thresholds).
TIER=ratchet step ratchet python3 tools/static/ratchet.py
# Each hard and ratchet static check fails its fixture (tools/static/fixtures/).
step static-fixtures tools/static/fixtures.sh
# Instruction counts of the gated rows against docs/hld/spec/bench-baseline.json (Callgrind,
# release profile; tools/bench/regress.py). One-sided: a row over its tolerance fails, a
# cheaper row passes. Without valgrind it prints a loud skip locally and fails under CI=true.
# The baseline's gate.mode = "report" prints the table and passes.
if [ "${GATE_EVENT:-}" = pull_request ]; then
	echo "== bench-regress: SKIP on pull_request (the merge queue runs it)"
else
	# The queue gates its five rows (gate-rows.json `queue`) on Ir alone, and passes with no
	# measuring when nothing the bench builds changed since the merge group's base commit
	# (GITHUB_EVENT_PATH's merge_group.base_sha, fetched shallow; an unreadable diff measures).
	# Every gated row runs after the merge (.github/workflows/bench-main.yml).
	bench_args=(--queue)
	if [ "${GATE_EVENT:-}" = merge_group ] && [ -n "${GITHUB_EVENT_PATH:-}" ]; then
		base_sha=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["merge_group"]["base_sha"])' "$GITHUB_EVENT_PATH" 2>/dev/null)
		if [ -n "$base_sha" ] && git fetch -q --depth=1 origin "$base_sha" 2>/dev/null; then
			bench_args+=(--changed-since "$base_sha")
		fi
	fi
	step bench-regress python3 tools/bench/regress.py "${bench_args[@]}"
fi
echo "gate: total $((SECONDS - t_start))s"
if [ ${#TIMEOUTS[@]} -gt 0 ]; then
	echo "gate: TIMEOUT ${TIMEOUTS[*]}"
	exit 1
fi
echo "gate: PASS"
