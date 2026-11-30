#!/usr/bin/env bash
# The gate: run before opening a PR; a PR merges only on a green gate (AGENTS.md).
# CI runs this same script (.github/workflows/gate.yml).
#
#   tools/gate.sh                    # every step, in order; stops at the first failure
#
# The last line is `gate: PASS` or `gate: FAIL <step>`; the exit status is 0 or 1.
# Bazelisk is fetched into .bin/ (gitignored) when missing, pinned by version and checksum;
# so are the static checks' tools (tools/static/tools.sh).
#
# Each step prints its tier: `hard` must pass; `ratchet` fails only on a violation
# not in its baseline (tools/static/baseline/). Report-only checks (coverage,
# mutants) are not here: tools/static/report.sh, the `report` CI job.
set -uo pipefail

cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

BAZELISK_VERSION=v1.30.0
BAZELISK_SHA256_LINUX_AMD64=a248ae2b2b62b5baebb748f6fba7203bff1a27e5d01b55399a8406744cb539e8
BAZELISK_SHA256_LINUX_ARM64=b2bcc040c213b44586b121bda6d983c35df121b917c3a7a66fb16f2fa0df1a4f

fail() {
	echo "gate: FAIL $1"
	exit 1
}

fetch_bazelisk() {
	[ -x .bin/bazelisk ] && return 0
	local arch sum
	case "$(uname -m)" in
	x86_64) arch=amd64 sum=$BAZELISK_SHA256_LINUX_AMD64 ;;
	aarch64 | arm64) arch=arm64 sum=$BAZELISK_SHA256_LINUX_ARM64 ;;
	*)
		echo "no pinned bazelisk for $(uname -m)"
		return 1
		;;
	esac
	mkdir -p .bin
	curl -fsSL -o .bin/bazelisk.part \
		"https://github.com/bazelbuild/bazelisk/releases/download/$BAZELISK_VERSION/bazelisk-linux-$arch" || return 1
	echo "$sum  .bin/bazelisk.part" | sha256sum -c --quiet - || return 1
	chmod +x .bin/bazelisk.part && mv .bin/bazelisk.part .bin/bazelisk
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
	rustup toolchain install "$want" --profile minimal --component clippy,rustfmt \
		--target x86_64-unknown-none --no-self-update >/dev/null || return 1
	rustc --version
}

# [TIER=ratchet] step NAME CMD...: runs CMD, prints its tier and time; on failure
# prints the verdict and exits.
step() {
	local name=$1 t0 rc
	shift
	echo "== $name [tier: ${TIER:-hard}]"
	t0=$SECONDS
	"$@"
	rc=$?
	echo "== $name: rc=$rc $((SECONDS - t0))s"
	[ "$rc" -eq 0 ] || fail "$name"
}

t_start=$SECONDS
step bazelisk fetch_bazelisk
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
step gen-tests python3 -m unittest tools/gen/test_gen.py
# The landing helpers (tools/orch) and the report script, on fixtures with stubbed git, gh and cargo (no network).
step orch-tests python3 -m unittest tools/orch/tests/test_orch.py
step report-tests python3 -m unittest tools/static/test_report.py
# The CI worker script (ops/runner), on a fake box with faked gh and ssh.
step runner-tests python3 -m unittest ops/runner/test_worker.py
# Static checks (tools/static/): pinned tools, then the quick text and policy checks.
step static-tools tools/static/tools.sh gate
step shell tools/static/check.sh shell
# py_compile and undefined names are hard; unused imports are a ratchet.
step python python3 tools/static/pycheck.py
step workflows python3 tools/static/workflows.py
step no-alloc tools/static/no_alloc.sh
step deny tools/static/check.sh deny
# The card-data tests (census floors, real-card games and sessions) read the pinned release
# through GX_ORACLE_DIR, the only way a sandboxed test can find it. The gate names it here, so
# every host runs them the same way; with the release linked a missing or broken file fails
# the test. Without the link they skip locally (said out loud) and the step fails under CI=true.
bazel_test() {
	local dir
	if dir=$(realpath -e .cards/oracle-grammar 2>/dev/null); then
		.bin/bazelisk test //... "--test_env=GX_ORACLE_DIR=$dir" --test_env=GX_ORACLE_REQUIRE=1
		return
	fi
	if [ "${CI:-}" = true ]; then
		echo "gate: .cards/oracle-grammar is not linked (tools/cards/fetch.sh links it): the card-data tests would skip"
		return 1
	fi
	echo "gate: SKIP card-data tests: .cards/oracle-grammar is not linked (tools/cards/fetch.sh)"
	.bin/bazelisk test //...
}
step bazel-test bazel_test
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
step bench-regress python3 tools/bench/regress.py
echo "gate: total $((SECONDS - t_start))s"
echo "gate: PASS"
