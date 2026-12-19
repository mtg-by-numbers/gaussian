#!/usr/bin/env bash
# preflight.sh: fast working-tree check a lane runs while working, before committing or pushing.
#
#   tools/orch/preflight.sh [--compile] [--bench] [--base REF] [--no-fetch]
#   tools/orch/preflight.sh --capped [--base REF] [--no-fetch]
#   tools/orch/preflight.sh --help
#
# Runs from any lane worktree over HEAD plus uncommitted working-tree changes (never modifies
# the index, HEAD, or anything in /tmp; temporary state lives under .spike/).
#
# Checks (default):
#   conflict    git merge-tree --write-tree against BASE (after fetching BASE's remote branch)
#   cap         changed/added crates/**/*.rs vs the 750-line warning and BASE count (WARN >= 710; never a FAIL:
#               file length alone refuses nothing, owner decision 2026-12-19, D-SIZE-1219)
#   size        tools/orch/prsize.py: production .rs lines against the merge base (WARN over 600, FAIL over 1,000;
#               tests, inline test modules, scenarios, docs and pins do not count) and WARN over 2,500 lines in all
#               without docs and pins (D-SIZE-1219; GX_PR_WARN, GX_PR_CAP, GX_TOTAL_WARN; bot/* and chunk/* SKIP)
#   lane        tools/ci/lanes.py --base BASE --head-ref BRANCH; WARN if branch matches no lane glob;
#               a FAIL names the label to add (`add label lane:<name>`)
#   pins        tools/ci/pins.py --base BASE (plus working-tree diff)
#   typebits    tools/static/typebits.py
#   bazel-data  tools/static/bazel_test_data.py
#   census-data tools/build/tests/census_data_test.py
#   mutant-points tools/static/mutant_points.py (every on(..) site has its POINTS row; no build)
#   test-binaries tools/static/test_binaries.py (one test binary per crate; no build)
#   install-check cargo test -p gx-alloc --test tests install:: , when the diff adds a crates/*/tests or benches file
#   rules-map   cargo test -p gx-scenario --test tests -- ledger corpus::every_scenario_dry_runs,
#               when the diff touches docs/rules/ or scenarios/; SKIP otherwise
#   docs-site   tools/site/build.py --check, when the diff touches docs/, tools/site/ or a page builder
#               (~6 s, as the gate's docs-site); SKIP otherwise or when the markdown package is missing
#   lanes-flat  tools/static/lanes_flat.py (no file in a subfolder of gx-front's lower/lanes; Bazel copies *.rs only)
#   fmt         cargo fmt --all --check
#   ratchet     tools/static/ratchet.py (nice -n 19, job budget)
#   docs        tools/spike/check.py
#   protected   .github/CODEOWNERS paths (+ docs/hld/spec/events.toml); FAIL: the PR needs the owner's
#               `owner-ok` label (send SIGN to the root). GX_PROTECTED_OK=<reason> is the root's alone; when
#               set, the step WARNs with an OVERRIDE line, repeated in the summary (seats never set it)
#   gen-tests   python3 -m unittest tools/gen/test_gen.py, when the diff touches docs/hld/spec/*.toml,
#               docs/hld/layouts/**, docs/hld/spec/layouts.lock or tools/gen/**; also tools/spike/test_freeze_check.py
#               (layout vs lock) for the spec TOMLs, layouts and the lock; SKIP otherwise
#   registry    cargo test -p gx-core --test tests marks_registry:: (nice -n 10, job budget), plus
#               gx-state's event_catalogue and gx-bench's replay_kinds (every folded kind has a replay
#               test) or gx-prog's op_catalogue, when the diff touches the link-id registry
#               (gx-core/src/marks), event kinds (spec/events.toml, gx-state/src/event) or the op table
#               (gx-prog/src/op); gx-bench's stall_repro (the stored state blobs) when the diff touches
#               docs/hld/layouts/ or gx-blob/src/schema.rs; SKIP otherwise
#   id-clash    WARN id clash: <space> <id> also in #N, for an id the branch adds to a hand-numbered space that
#               another open pull request adds (tools/orch/id_clash.py, gh; silent offline; never a failure)
#   downstream  WARN listing the crates that depend on touched gx-ir/front/compile/core/view/prog/state/search
#               src (tools/ci/scope.py, as `tools/gate.sh --group test --pr` picks them); prints only
#
# Optional checks:
#   --compile  cargo check --workspace --all-targets (nice -n 19, job budget); runs without the flag
#              when the diff touches crates/gx-ir/src or adds a field to an existing pub struct
#   --bench    tools/bench/regress.py --report --changed-since BASE; FAIL rows over +0.25%
#   --capped   print every crates/**/*.rs over 710 lines on BASE (`path lines`) and exit
#   --base REF base ref to compare against (default $ORCH_BASE, origin/main)
#   --no-fetch skip `git fetch` before comparing against BASE
#
# Exit status: 0 PASS (including WARN/SKIP); 1 one or more checks FAIL; 2 usage or environment.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/orch/lib.sh
. "$HERE/lib.sh"

export PATH="$HOME/.cargo/bin:$PATH"
SOFT_CAP=${GX_SOFT_CAP:-750}
WARN_CAP=$((SOFT_CAP - 40))
PR_WARN=${GX_PR_WARN:-600}
PR_CAP=${GX_PR_CAP:-1000}
TOTAL_WARN=${GX_TOTAL_WARN:-2500}
BENCH_BUDGET=0.25
# shellcheck source=tools/lib/jobs.sh
. "$HERE/../lib/jobs.sh"
JOBS=$(gx_jobs)

capped=0 compile=0 bench=0 no_fetch=0 base=""
usage() {
	echo "usage: tools/orch/preflight.sh [--compile] [--bench] [--capped] [--base REF] [--no-fetch]" >&2
	exit 2
}
while [ $# -gt 0 ]; do
	case "$1" in
	-h | --help) orch_help "$0"; exit 0 ;;
	--capped) capped=1; shift ;;
	--compile) compile=1; shift ;;
	--bench) bench=1; shift ;;
	--no-fetch) no_fetch=1; shift ;;
	--base) [ $# -ge 2 ] || usage; base=$2; shift 2 ;;
	-*) echo "preflight: unknown option $1 (see --help)" >&2; exit 2 ;;
	*) usage ;;
	esac
done

orch_init || exit 2
wt=$(git rev-parse --show-toplevel 2>/dev/null) || {
	echo "preflight: not inside a git worktree" >&2
	exit 2
}
cd "$wt" || exit 2
[ -d "$wt/.bin/python/bin" ] && export PATH="$wt/.bin/python/bin:$PATH"
base=${base:-$ORCH_BASE}

fetch_base() {
	local quiet_fail=${1:-0} remote bbranch
	[ "$no_fetch" = 1 ] && return 0
	case "$base" in
	*/*)
		remote=${base%%/*}
		bbranch=${base#*/}
		if git remote get-url "$remote" >/dev/null 2>&1; then
			if ! git fetch -q "$remote" "$bbranch" 2>/dev/null; then
				[ "$quiet_fail" = 1 ] && return 0
				return 1
			fi
		fi
		;;
	esac
	return 0
}

if [ "$capped" = 1 ]; then
	fetch_base 1
	base_sha=$(git rev-parse --verify "$base" 2>/dev/null) || {
		echo "preflight: cannot resolve base $base" >&2
		exit 2
	}
	rc=0
	python3 - "$base_sha" "$WARN_CAP" <<'PY' || rc=$?
import subprocess, sys
base_sha, thresh = sys.argv[1], int(sys.argv[2])
ls = subprocess.run(["git", "ls-tree", "-r", base_sha, "--", "crates"], capture_output=True, text=True, check=True)
entries = []
for line in ls.stdout.splitlines():
    meta, path = line.split("\t", 1)
    if path.endswith(".rs"):
        oid = meta.split()[2]
        entries.append((oid, path))
if not entries:
    sys.exit(0)
p = subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
assert p.stdin and p.stdout
for oid, _ in entries:
    p.stdin.write((oid + "\n").encode())
p.stdin.close()
for _, path in entries:
    hdr = p.stdout.readline().decode().split()
    size = int(hdr[2])
    body = p.stdout.read(size)
    p.stdout.read(1)  # trailing LF
    n = body.count(b"\n") + (1 if body and not body.endswith(b"\n") else 0)
    if n > thresh:
        print(f"{path} {n}")
p.wait()
PY
	exit "$rc"
fi

mkdir -p "$wt/.spike"
TMP_DIR="$wt/.spike/preflight.$$"
mkdir -p "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

t_all=$SECONDS
FAILS=()
WARNS=()
OVERRIDES=()

report() {
	local name=$1 status=$2 dt=$3 msg=$4
	printf 'preflight: %-10s %-4s (%ds) — %s\n' "$name" "$status" "$dt" "$msg"
	case "$status" in
	FAIL) FAILS+=("$name") ;;
	WARN) WARNS+=("$name") ;;
	esac
}

# Build a synthetic commit for HEAD + uncommitted working tree (never touching the real index or refs).
make_snapshot() {
	local idx="$TMP_DIR/index" head_tree wt_tree
	head_tree=$(git rev-parse 'HEAD^{tree}')
	GIT_INDEX_FILE="$idx" git read-tree HEAD
	GIT_INDEX_FILE="$idx" git add -A . >/dev/null 2>&1
	GIT_INDEX_FILE="$idx" git rm -rf --cached --quiet --ignore-unmatch -- .spike >/dev/null 2>&1 || true
	wt_tree=$(GIT_INDEX_FILE="$idx" git write-tree)
	if [ "$wt_tree" = "$head_tree" ]; then
		git rev-parse HEAD
	else
		git -c user.name=preflight -c user.email=preflight@local commit-tree "$wt_tree" -p HEAD -m "preflight snapshot"
	fi
}

# 1. conflict
t0=$SECONDS
fetch_ok=1
if ! fetch_base 0; then
	fetch_ok=0
fi
base_sha=$(git rev-parse --verify "$base" 2>/dev/null || true)
head_sha=$(git rev-parse --verify HEAD 2>/dev/null || true)
if [ "$fetch_ok" = 0 ]; then
	report conflict FAIL $((SECONDS - t0)) "cannot fetch $base"
elif [ -z "$base_sha" ] || [ -z "$head_sha" ]; then
	report conflict FAIL $((SECONDS - t0)) "cannot resolve base ($base) or HEAD"
else
	wt_commit=$(make_snapshot)
	mb=$(git merge-base "$base_sha" "$head_sha" 2>/dev/null || printf '%s' "$base_sha")
	mt_rc=0
	mt_out=$(git merge-tree --write-tree --name-only "$base_sha" "$wt_commit" 2>&1) || mt_rc=$?
	if [ "$mt_rc" -eq 0 ]; then
		report conflict PASS $((SECONDS - t0)) "merges cleanly with $base"
	else
		cfiles=$(printf '%s\n' "$mt_out" | awk 'NR==1{next} /^$/{exit} {print}' | paste -sd ', ' -)
		[ -n "$cfiles" ] || cfiles=$(printf '%s\n' "$mt_out" | head -3 | paste -sd '; ' -)
		report conflict FAIL $((SECONDS - t0)) "conflicts with $base: $cfiles"
	fi
fi

# Ensure wt_commit and mb are available even if fetch failed above.
if [ -z "${wt_commit:-}" ] && [ -n "$head_sha" ]; then
	wt_commit=$(make_snapshot)
fi
if [ -z "${mb:-}" ] && [ -n "$base_sha" ] && [ -n "$head_sha" ]; then
	mb=$(git merge-base "$base_sha" "$head_sha" 2>/dev/null || printf '%s' "$base_sha")
fi

# Collect all paths changed in mb..wt_commit (committed + uncommitted working tree).
changed_file="$TMP_DIR/changed.txt"
: >"$changed_file"
if [ -n "${mb:-}" ] && [ -n "${wt_commit:-}" ]; then
	git diff --name-only --no-renames "$mb" "$wt_commit" >"$changed_file"
fi

# 2. cap
t0=$SECONDS
if [ -z "${base_sha:-}" ] || [ -z "${wt_commit:-}" ]; then
	report cap SKIP $((SECONDS - t0)) "no base or HEAD"
else
	cap_out=$(python3 - "$base_sha" "$mb" "$wt_commit" "$SOFT_CAP" "$WARN_CAP" <<'PY'
import subprocess, sys
base_sha, mb, wt_commit, soft, warn = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
p = subprocess.run(
    ["git", "diff", "--name-only", "--no-renames", "--diff-filter=AM", mb, wt_commit, "--", ":(glob)crates/**/*.rs"],
    capture_output=True, text=True, check=True,
)
files = [f for f in p.stdout.splitlines() if f]

def count_blob(rev, path):
    r = subprocess.run(["git", "cat-file", "-p", f"{rev}:{path}"], capture_output=True)
    if r.returncode != 0:
        return 0
    b = r.stdout
    return b.count(b"\n") + (1 if b and not b.endswith(b"\n") else 0)

def count_file(path):
    with open(path, "rb") as fh:
        b = fh.read()
    return b.count(b"\n") + (1 if b and not b.endswith(b"\n") else 0)

warns = []
for f in files:
    n = count_file(f)
    was = count_blob(base_sha, f)
    if n > soft and n > was:
        warns.append(f"{f} ({n} lines, was {was}, over the {soft}-line warning: split it if it is a hot spot)")
    elif n > soft:
        warns.append(f"{f} ({n} lines, over {soft}, unchanged/shrunk from {was})")
    elif n >= warn:
        warns.append(f"{f} ({n} lines, within {soft - warn} of {soft})")

if warns:
    print("WARN\t" + "; ".join(warns))
else:
    print(f"PASS\t{len(files)} changed .rs file(s), all under {warn} lines")
PY
	)
	cap_status=${cap_out%%$'\t'*}
	cap_msg=${cap_out#*$'\t'}
	report cap "$cap_status" $((SECONDS - t0)) "$cap_msg"
fi

# 2b. size (D-SIZE-1219)
t0=$SECONDS
size_branch=$(git branch --show-current 2>/dev/null || true)
if [ -z "${mb:-}" ] || [ -z "${wt_commit:-}" ] || [ ! -f "$HERE/prsize.py" ]; then
	report size SKIP $((SECONDS - t0)) "no base, HEAD or tools/orch/prsize.py"
elif case $size_branch in bot/* | chunk/*) true ;; *) false ;; esac; then
	report size SKIP $((SECONDS - t0)) "$size_branch is exempt"
else
	size_out=$(python3 "$HERE/prsize.py" "$mb" "$wt_commit" --warn "$PR_WARN" --cap "$PR_CAP" --total-warn "$TOTAL_WARN")
	report size "${size_out%%$'\t'*}" $((SECONDS - t0)) "${size_out#*$'\t'}"
fi

# 3. lane
t0=$SECONDS
branch=$(git branch --show-current 2>/dev/null || true)
[ -n "$branch" ] || branch=$(git rev-parse --abbrev-ref HEAD 2>/dev/null || printf 'HEAD')
if [ ! -f tools/ci/lanes.py ] || [ -z "${base_sha:-}" ]; then
	report lane SKIP $((SECONDS - t0)) "tools/ci/lanes.py or base absent"
else
	lane_rc=0
	lane_out=$(python3 tools/ci/lanes.py --base "$base_sha" --head-ref "$branch" 2>&1) || lane_rc=$?
	# Also check working-tree changes and whether the branch name matches any lane glob.
	lane_extra=$(python3 - "$base_sha" "$branch" "$changed_file" <<'PY'
import os, subprocess, sys
sys.path.insert(0, os.path.abspath("tools/ci"))
import lanes

base_sha, branch, changed_file = sys.argv[1], sys.argv[2], sys.argv[3]
shown = subprocess.run(["git", "show", f"{base_sha}:{lanes.FILE}"], capture_output=True, text=True)
if shown.returncode != 0:
    print("OK\t")
    sys.exit(0)
try:
    _, lane_list = lanes.load(shown.stdout)
except ValueError as err:
    print(f"FAIL\t{err}")
    sys.exit(0)
notes = []
if lane_list and not any(lanes.member(l, branch, []) for l in lane_list):
    notes.append(f"branch '{branch}' matches no lane glob")
with open(changed_file) as fh:
    paths = [p.strip() for p in fh if p.strip()]
bad = lanes.violations(lane_list, paths, branch, [])
if bad:
    summary = ", ".join(f"{p} ({'/'.join(o)})" for p, o in bad[:4])
    if len(bad) > 4:
        summary += f" (+{len(bad) - 4} more)"
    notes.append(f"touches claimed paths: {summary}")
    need = sorted({o for _, owners in bad for o in owners})
    notes.append(" or ".join(f"add label lane:{n}" for n in need))
if bad:
    print("FAIL\t" + "; ".join(notes))
elif notes:
    print("WARN\t" + "; ".join(notes))
else:
    print("OK\t")
PY
	)
	extra_status=${lane_extra%%$'\t'*}
	extra_msg=${lane_extra#*$'\t'}
	if [ "$lane_rc" -ne 0 ] || [ "$extra_status" = FAIL ]; then
		msg=$(printf '%s\n' "$lane_out" | tail -1)
		[ -n "$extra_msg" ] && msg="$msg; $extra_msg"
		report lane FAIL $((SECONDS - t0)) "$msg"
	elif printf '%s\n' "$lane_out" | grep -q 'lanes: WARN' || [ "$extra_status" = WARN ]; then
		msg=${extra_msg:-$(printf '%s\n' "$lane_out" | grep -m1 'lanes: WARN')}
		report lane WARN $((SECONDS - t0)) "$msg"
	else
		report lane PASS $((SECONDS - t0)) "branch '$branch' ok"
	fi
fi

# 4. pins
t0=$SECONDS
if [ ! -f tools/ci/pins.py ] || [ -z "${base_sha:-}" ]; then
	report pins SKIP $((SECONDS - t0)) "tools/ci/pins.py or base absent"
else
	pins_rc=0
	pins_out=$(python3 tools/ci/pins.py --base "$base_sha" 2>&1) || pins_rc=$?
	pins_wt=$(python3 - "$changed_file" <<'PY'
import os, sys
sys.path.insert(0, os.path.abspath("tools/ci"))
import pins
with open(sys.argv[1]) as fh:
    paths = [p.strip() for p in fh if p.strip()]
hit = pins.problems(paths)
if hit:
    print(", ".join(hit))
PY
	)
	if [ "$pins_rc" -ne 0 ]; then
		report pins FAIL $((SECONDS - t0)) "$(printf '%s\n' "$pins_out" | head -3 | paste -sd '; ' -)"
	elif [ -n "$pins_wt" ]; then
		report pins FAIL $((SECONDS - t0)) "working tree edits derived pin(s): $pins_wt"
	else
		report pins PASS $((SECONDS - t0)) "no derived pin touched"
	fi
fi

# 5. typebits
t0=$SECONDS
if [ ! -f tools/static/typebits.py ]; then
	report typebits SKIP $((SECONDS - t0)) "tools/static/typebits.py absent"
else
	if tb_out=$(python3 tools/static/typebits.py 2>&1); then
		report typebits PASS $((SECONDS - t0)) "ok"
	else
		report typebits FAIL $((SECONDS - t0)) "$(printf '%s\n' "$tb_out" | head -3 | paste -sd '; ' -)"
	fi
fi

# 6. bazel-data
# Every test source a `gx_tests` target compiles, and the data it reads, is listed in the
# crate's BUILD.bazel (a Cargo run cannot see the miss; #1969 and #2011 were red only in Bazel).
t0=$SECONDS
if [ ! -f tools/static/bazel_test_data.py ]; then
	report bazel-data SKIP $((SECONDS - t0)) "tools/static/bazel_test_data.py absent"
else
	if bd_out=$(python3 tools/static/bazel_test_data.py 2>&1); then
		report bazel-data PASS $((SECONDS - t0)) "ok"
	else
		bad=$(printf '%s\n' "$bd_out" | grep '^bazel-test-data: crates/' | head -3 | paste -sd '; ' -)
		[ -n "$bad" ] || bad=$(printf '%s\n' "$bd_out" | tail -2 | paste -sd '; ' -)
		report bazel-data FAIL $((SECONDS - t0)) "$bad"
	fi
fi

# 7. census-data
# A test that reads the shared lowered table through the cache says so in its crate's BUILD
# (`census_data`). The Bazel target runs only when a diff reaches //tools/build, so #2016 (a new
# gx-front/tests/copy_of.rs) merged without the listing and main went red.
t0=$SECONDS
if [ ! -f tools/build/tests/census_data_test.py ]; then
	report census-data SKIP $((SECONDS - t0)) "tools/build/tests/census_data_test.py absent"
else
	if cd_out=$(python3 tools/build/tests/census_data_test.py 2>&1); then
		report census-data PASS $((SECONDS - t0)) "ok"
	else
		bad=$(printf '%s\n' "$cd_out" | grep -F ' (test ' | head -3 | paste -sd '; ' -)
		[ -n "$bad" ] || bad=$(printf '%s\n' "$cd_out" | grep -E '^(FAILED|AssertionError)' | head -2 | paste -sd '; ' -)
		[ -n "$bad" ] || bad=$(printf '%s\n' "$cd_out" | tail -2 | paste -sd '; ' -)
		report census-data FAIL $((SECONDS - t0)) "$bad"
	fi
fi

# Engine points: every on(..) site has its POINTS row (the gate's static step); no build.
t0=$SECONDS
if [ ! -f tools/static/mutant_points.py ]; then
	report mutant-points SKIP $((SECONDS - t0)) "tools/static/mutant_points.py absent"
else
	if sc_out=$(python3 tools/static/mutant_points.py 2>&1); then
		report mutant-points PASS $((SECONDS - t0)) "ok"
	else
		report mutant-points FAIL $((SECONDS - t0)) "$(printf '%s\n' "$sc_out" | head -3 | paste -sd ';' -)"
	fi
fi

# One test binary per crate's integration tests (the gate's static step); no build.
t0=$SECONDS
if [ ! -f tools/static/test_binaries.py ]; then
	report test-binaries SKIP $((SECONDS - t0)) "tools/static/test_binaries.py absent"
else
	if sc_out=$(python3 tools/static/test_binaries.py 2>&1); then
		report test-binaries PASS $((SECONDS - t0)) "ok"
	else
		report test-binaries FAIL $((SECONDS - t0)) "$(printf '%s\n' "$sc_out" | head -3 | paste -sd ';' -)"
	fi
fi

# A lane file in a subfolder builds under Cargo but not Bazel's lanes_list (#5384); no build.
t0=$SECONDS
if [ ! -f tools/static/lanes_flat.py ]; then
	report lanes-flat SKIP $((SECONDS - t0)) "tools/static/lanes_flat.py absent"
elif sc_out=$(python3 tools/static/lanes_flat.py 2>&1); then
	report lanes-flat PASS $((SECONDS - t0)) "ok"
else
	report lanes-flat FAIL $((SECONDS - t0)) "$(printf '%s\n' "$sc_out" | head -3 | paste -sd ';' -)"
fi

# 8. fmt
t0=$SECONDS
if [ ! -f Cargo.toml ]; then
	report fmt SKIP $((SECONDS - t0)) "no Cargo.toml"
else
	if fmt_out=$(cargo fmt --all --check 2>&1); then
		report fmt PASS $((SECONDS - t0)) "ok"
	else
		first=$(printf '%s\n' "$fmt_out" | grep -m1 '^Diff in ' || printf '%s\n' "$fmt_out" | head -1)
		report fmt FAIL $((SECONDS - t0)) "${first:-unformatted files (run cargo fmt)}"
	fi
fi

# 9. ratchet
t0=$SECONDS
if [ ! -f tools/static/ratchet.py ]; then
	report ratchet SKIP $((SECONDS - t0)) "tools/static/ratchet.py absent"
else
	if rat_out=$(nice -n 19 env CARGO_BUILD_JOBS="$JOBS" python3 tools/static/ratchet.py 2>&1); then
		summary=$(printf '%s\n' "$rat_out" | grep -m1 '^ratchet: [0-9]' || printf 'ok')
		report ratchet PASS $((SECONDS - t0)) "$summary"
	else
		bad=$(printf '%s\n' "$rat_out" | grep '^ratchet: NEW ' | head -3 | paste -sd '; ' -)
		[ -n "$bad" ] || bad=$(printf '%s\n' "$rat_out" | tail -2 | paste -sd '; ' -)
		report ratchet FAIL $((SECONDS - t0)) "$bad"
	fi
fi

# 10. docs
t0=$SECONDS
if [ ! -f tools/spike/check.py ]; then
	report docs SKIP $((SECONDS - t0)) "tools/spike/check.py absent"
else
	if doc_out=$(python3 tools/spike/check.py 2>&1); then
		summary=$(printf '%s\n' "$doc_out" | head -1)
		report docs PASS $((SECONDS - t0)) "$summary"
	else
		bad=$(printf '%s\n' "$doc_out" | tail -5 | paste -sd '; ' -)
		report docs FAIL $((SECONDS - t0)) "$bad"
	fi
fi

# 11. protected
t0=$SECONDS
prot_out=$(python3 - "${base_sha:-}" "$changed_file" <<'PY'
import fnmatch, os, subprocess, sys
base_sha, changed_file = sys.argv[1], sys.argv[2]

codeowners = ""
if base_sha:
    r = subprocess.run(["git", "show", f"{base_sha}:.github/CODEOWNERS"], capture_output=True, text=True)
    if r.returncode == 0:
        codeowners = r.stdout
if not codeowners and os.path.exists(".github/CODEOWNERS"):
    with open(".github/CODEOWNERS") as fh:
        codeowners = fh.read()

patterns = []
for raw in codeowners.splitlines():
    line = raw.strip()
    if not line or line.startswith("#"):
        continue
    pat = line.split()[0].lstrip("/")
    if pat:
        patterns.append(pat)

# Also guard the event-kinds spec file alongside CODEOWNERS.
if "docs/hld/spec/events.toml" not in patterns and os.path.exists("docs/hld/spec/events.toml"):
    patterns.append("docs/hld/spec/events.toml")

if not patterns:
    print("SKIP\tno .github/CODEOWNERS")
    sys.exit(0)

def matches(path, pat):
    if pat.endswith("/"):
        return path.startswith(pat)
    if any(c in pat for c in "*?["):
        return fnmatch.fnmatchcase(path, pat)
    return path == pat or path.startswith(pat + "/")

with open(changed_file) as fh:
    changed = [p.strip() for p in fh if p.strip()]

hits = [p for p in changed if any(matches(p, pat) for pat in patterns)]
if not hits:
    print("PASS\tno protected paths touched")
else:
    ok = os.environ.get("GX_PROTECTED_OK", "").strip()
    listed = ", ".join(hits)
    if ok:
        print(f"WARN\tOVERRIDE GX_PROTECTED_OK={ok} set by this caller; seats and helpers never set it (R52): {listed}")
    else:
        print(f"FAIL\tprotected path(s) touched: {listed}; the PR needs the owner's owner-ok label: "
              "send SIGN to the root (never set GX_PROTECTED_OK)")
PY
)
prot_status=${prot_out%%$'\t'*}
prot_msg=${prot_out#*$'\t'}
report protected "$prot_status" $((SECONDS - t0)) "$prot_msg"
case "$prot_msg" in OVERRIDE*) OVERRIDES+=("${prot_msg%%: *}") ;; esac

# 11a. docs-site: the gate's docs-site build check (a nav title over 26 characters, a broken link)
# ran only in CI (#4300, #4311). Same trigger paths as the gate; the pinned markdown package must
# already be importable (no install here), else SKIP with a line saying so.
t0=$SECONDS
if ! grep -qE '^(docs/|tools/site/|tools/spike/site\.py$|tools/bench/(page|charts|manifest|notes|scaling_page|speed_sections)\.py$)' "$changed_file"; then
	report docs-site SKIP $((SECONDS - t0)) "no docs/ or tools/site/ change"
elif [ ! -f tools/site/build.py ]; then
	report docs-site SKIP $((SECONDS - t0)) "tools/site/build.py absent"
elif ! python3 -c 'import markdown' 2>/dev/null; then
	report docs-site SKIP $((SECONDS - t0)) "python markdown package missing offline (CI runs this check)"
elif sc_out=$(python3 tools/site/build.py --check 2>&1); then
	report docs-site PASS $((SECONDS - t0)) "ok"
else
	report docs-site FAIL $((SECONDS - t0)) "$(printf '%s\n' "$sc_out" | head -3 | paste -sd ';' -)"
fi

# 11b. gen-tests: a spec TOML, layout or generator change can break tools/gen/test_gen.py, which
# only the gate's static group ran (R54: a PR called clean from cargo tests went red on gen-tests).
t0=$SECONDS
if ! grep -qE '^(docs/hld/spec/[^/]*\.toml$|docs/hld/spec/layouts\.lock$|docs/hld/layouts/|tools/gen/)' "$changed_file"; then
	report gen-tests SKIP $((SECONDS - t0)) "no spec TOML, layout or tools/gen change"
elif [ ! -f tools/gen/test_gen.py ]; then
	report gen-tests SKIP $((SECONDS - t0)) "tools/gen/test_gen.py absent"
elif gen_out=$(python3 -m unittest tools/gen/test_gen.py 2>&1); then
	gen_ok="python3 -m unittest tools/gen/test_gen.py ok"
else
	gen_bad=$(printf '%s\n' "$gen_out" | grep -E '^(FAIL|ERROR):' | head -3 | paste -sd '; ' -)
	[ -n "$gen_bad" ] || gen_bad=$(printf '%s\n' "$gen_out" | tail -2 | paste -sd '; ' -)
fi
# check.py accepts a carve that is not in the layout lock yet; only this test compares the two (#4648). 0.3 s.
if [ -f tools/spike/test_freeze_check.py ] &&
	grep -qE '^(docs/hld/spec/[^/]*\.toml$|docs/hld/spec/layouts\.lock$|docs/hld/layouts/)' "$changed_file"; then
	if fz_out=$(python3 -m unittest tools/spike/test_freeze_check.py 2>&1); then
		gen_ok="${gen_ok:+$gen_ok, }test_freeze_check ok"
	else
		fz=$(printf '%s\n' "$fz_out" | grep -E '^(FAIL|ERROR):' | head -3 | paste -sd '; ' -)
		[ -n "$fz" ] || fz=$(printf '%s\n' "$fz_out" | tail -2 | paste -sd '; ' -)
		gen_bad="${gen_bad:+$gen_bad; }test_freeze_check: $fz (repair: python3 tools/spike/freeze_check.py --write)"
	fi
fi
if [ -n "${gen_bad:-}" ]; then
	report gen-tests FAIL $((SECONDS - t0)) "$gen_bad"
elif [ -n "${gen_ok:-}" ]; then
	report gen-tests PASS $((SECONDS - t0)) "$gen_ok"
fi

# 11c. registry: a new link id, event kind or op must pass the registries' tests, which main may
# have gained since the branch was cut (R59: two PRs went red on marks_registry after a rebase), and a
# newly folded event kind needs a replay test (#4604 went red on replay_kinds in CI).
t0=$SECONDS
reg=()
# A layout or schema change moves the stored state blobs (#4648; ~45 s with the dependencies built).
grep -qE '^(docs/hld/layouts/|crates/gx-blob/src/schema\.rs$)' "$changed_file" && reg+=(gx-bench:stall_repro)
if grep -qE '^(crates/gx-core/src/marks(\.rs$|/)|docs/hld/spec/events\.toml$|crates/gx-state/src/event(\.rs$|/)|crates/gx-prog/src/op(\.rs$|/))' "$changed_file"; then
	reg+=(gx-core:marks_registry)
fi
grep -qE '^(docs/hld/spec/events\.toml$|crates/gx-state/src/event(\.rs$|/))' "$changed_file" && reg+=(gx-state:event_catalogue gx-bench:replay_kinds)
grep -qE '^crates/gx-prog/src/op(\.rs$|/)' "$changed_file" && reg+=(gx-prog:op_catalogue)
if [ "${#reg[@]}" -eq 0 ]; then
	report registry SKIP $((SECONDS - t0)) "no link id, event kind or op change"
else
	reg_ran=() reg_bad=()
	for ct in "${reg[@]}"; do
		c=${ct%%:*} t=${ct#*:}
		[ -f "crates/$c/tests/$t.rs" ] || continue
		reg_ran+=("$c/$t")
		if ! reg_out=$(nice -n 10 env CARGO_BUILD_JOBS="$JOBS" cargo test -q -p "$c" --test tests "$t::" 2>&1); then
			first=$(printf '%s\n' "$reg_out" | grep -m1 -E "panicked at|^error" || printf '%s\n' "$reg_out" | tail -1)
			if [ "$t" = stall_repro ]; then
				fix="re-migrate the blobs with tools/bench/stall_repro_migrate.py"
				grep -q -- '--write' tools/bench/stall_repro_migrate.py 2>/dev/null && fix="repair: python3 tools/bench/stall_repro_migrate.py --write"
				first="$first ($fix)"
			fi
			reg_bad+=("$c/$t: $first")
		fi
	done
	if [ "${#reg_ran[@]}" -eq 0 ]; then
		report registry SKIP $((SECONDS - t0)) "registry tests absent"
	elif [ "${#reg_bad[@]}" -gt 0 ]; then
		report registry FAIL $((SECONDS - t0)) "$(printf '%s; ' "${reg_bad[@]}")"
	else
		report registry PASS $((SECONDS - t0)) "${reg_ran[*]} ok"
	fi
fi

# 11c2. install-check: a new test or bench file without `gx_alloc::install!();` failed the lint group
# (#4378, #4394) after the push; gx-alloc's own install test finds it. Runs only when the diff ADDS a file.
t0=$SECONDS
added_bins=$(git diff --name-only --no-renames --diff-filter=A "$mb" "$wt_commit" 2>/dev/null |
	grep -E '^crates/[^/]+/(tests|benches)/[^/]+\.rs$' | head -1 || true)
if [ -z "$added_bins" ]; then
	report install-check SKIP $((SECONDS - t0)) "no added test or bench file"
elif [ ! -f crates/gx-alloc/tests/install.rs ]; then
	report install-check SKIP $((SECONDS - t0)) "crates/gx-alloc/tests/install.rs absent"
elif ic_out=$(nice -n 10 env CARGO_BUILD_JOBS="$JOBS" cargo test -q -p gx-alloc --test tests install:: 2>&1); then
	report install-check PASS $((SECONDS - t0)) "gx-alloc install:: ok ($added_bins added)"
else
	first=$(printf '%s\n' "$ic_out" | grep -m1 -E "panicked at|^error" || printf '%s\n' "$ic_out" | tail -1)
	report install-check FAIL $((SECONDS - t0)) "$first"
fi

# 11c3. rules-map: rules-map and scenario ledger checks failed only in CI (#5693, #5720).
t0=$SECONDS
if ! grep -qE '^(docs/rules/|scenarios/)' "$changed_file"; then
	report rules-map SKIP $((SECONDS - t0)) "no docs/rules/ or scenarios/ change"
elif [ ! -f crates/gx-scenario/tests/ledger.rs ]; then
	report rules-map SKIP $((SECONDS - t0)) "crates/gx-scenario/tests/ledger.rs absent"
elif rm_out=$(nice -n 10 env CARGO_BUILD_JOBS="$JOBS" RUST_TEST_THREADS="${RUST_TEST_THREADS:-$JOBS}" cargo test -q -p gx-scenario --test tests -- ledger corpus::every_scenario_dry_runs 2>&1); then
	report rules-map PASS $((SECONDS - t0)) "gx-scenario ledger + dry-run ok"
else
	failed=$(printf '%s\n' "$rm_out" | awk '/^failures:$/{p=1; next} p && /^    [^ ]/{sub(/^    /, ""); print} p && /^$/{p=0}' | head -3 | paste -sd ', ' -)
	[ -n "$failed" ] || failed=$(printf '%s\n' "$rm_out" | grep -m1 -E "panicked at|^error" || printf '%s\n' "$rm_out" | tail -1)
	report rules-map FAIL $((SECONDS - t0)) "$failed"
fi

# 11d. downstream: a change to engine, IR or compile behaviour can break a crate that depends on it
# (R62: a PR green on its touched crates broke a downstream end-to-end game). Prints only.
t0=$SECONDS
if grep -qE '^crates/gx-(ir|front|compile|core|view|prog|state|search)/src/' "$changed_file"; then
	down=$(python3 - "$changed_file" <<'PY' 2>&1
import os, re, sys
sys.path.insert(0, os.path.abspath("tools/ci"))
with open(sys.argv[1]) as fh:
    files = [p.strip() for p in fh if p.strip()]
touched = sorted({f.split("/")[1] for f in files if re.match(r"crates/gx-(ir|front|compile|core|view|prog|state|search)/src/", f)})
try:
    import scope, paths  # the crate picker `tools/gate.sh --group test --pr` uses
    res = scope.classify(files, scope.build(paths.load_meta()))
    deps = [c for c in res["affected"] if c not in res["own"]]
    listed = ", ".join(deps) if deps else "none"
except Exception as err:  # no workspace metadata: still say what to run
    listed = f"unknown ({str(err).splitlines()[-1] if str(err) else type(err).__name__})"
print(f"{', '.join(touched)} touched; crates that depend on them: {listed}")
PY
	)
	report downstream WARN $((SECONDS - t0)) "$down; cargo test --lib does not run the integration tests; run tools/gate.sh --group test --pr before calling the work clean"
fi

# 11e. id-clash: an id this branch adds to a hand-numbered space (tally, atom kind, needs bit,
# counted kind, act kind, link id) that another open pull request adds too (#4589). Advisory:
# never a failure, silent without a network (tools/orch/id_clash.py).
t0=$SECONDS
if grep -qE '^crates/gx-(prog/src/(spell/tally|filter/atom|filter/needs|enter)|state/src/event/emit/act_kind|core/src/marks)\.rs$' "$changed_file"; then
	clash=$(python3 "$HERE/id_clash.py" --base "$mb" --head "$wt_commit" --self "$branch" 2>/dev/null || true)
	if [ -n "$clash" ]; then
		report id-clash WARN $((SECONDS - t0)) "$(printf '%s\n' "$clash" | paste -sd ';' -)"
	fi
fi

# 12. compile (--compile, or when the diff touches crates/gx-ir/src or adds a field to a pub struct)
# A crate that names a shared struct breaks when a PR adds a field and does not update the user
# (#3195, #3197, #2315, #2651); `cargo check --workspace --all-targets` (no tests run) finds it.
compile_why=""
if [ "$compile" = 1 ]; then
	compile_why="--compile"
elif [ -s "$changed_file" ] && [ -n "${mb:-}" ] && [ -n "${wt_commit:-}" ]; then
	compile_why=$(python3 - "$mb" "$wt_commit" "$changed_file" <<'PY'
import re, subprocess, sys
mb, head, changed_file = sys.argv[1:4]
with open(changed_file) as fh:
    paths = [p.strip() for p in fh if p.strip()]
ir = [p for p in paths if p.startswith("crates/gx-ir/src/")]
if ir:
    print("diff touches crates/gx-ir/src (" + ir[0] + ")")
    sys.exit(0)

def blob(rev, path):
    r = subprocess.run(["git", "cat-file", "-p", f"{rev}:{path}"], capture_output=True)
    return r.stdout.decode("utf-8", "replace") if r.returncode == 0 else None

def strip(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)

HEAD = re.compile(r"\bpub(?:\([^)]*\))?\s+struct\s+(\w+)[^;{(]*?([{(])")

def structs(text):
    """name -> set of field names (tuple structs: positions) for every pub struct."""
    text = strip(text)
    out = {}
    for m in HEAD.finditer(text):
        open_c = m.group(2)
        depth, i = 1, m.end()
        start = i
        while i < len(text) and depth:
            if text[i] in "{([":
                depth += 1
            elif text[i] in "})]":
                depth -= 1
            i += 1
        top, depth = [], 0
        for c in text[start:i - 1]:
            if c in "{([":
                depth += 1
            elif c in "})]":
                depth -= 1
            elif depth == 0:
                top.append(c)
        flat = "".join(top)
        if open_c == "{":
            fields = set(re.findall(r"(?:^|[,\s])(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:(?!:)", flat))
        else:
            fields = {f"#{n}" for n, part in enumerate(x for x in flat.split(",") if x.strip())}
        out[m.group(1)] = fields
    return out

for path in paths:
    if not (path.startswith("crates/") and path.endswith(".rs")):
        continue
    old = blob(mb, path)
    new = blob(head, path)
    if old is None or new is None:
        continue
    before, after = structs(old), structs(new)
    for name, fields in after.items():
        if name in before and fields - before[name]:
            added = ", ".join(sorted(fields - before[name]))
            print(f"diff adds field {added} to pub struct {name} ({path})")
            sys.exit(0)
PY
	)
fi
if [ -n "$compile_why" ]; then
	t0=$SECONDS
	if [ ! -f Cargo.toml ]; then
		report compile SKIP $((SECONDS - t0)) "no Cargo.toml"
	else
		if comp_out=$(nice -n 19 env CARGO_BUILD_JOBS="$JOBS" cargo check --workspace --all-targets 2>&1); then
			report compile PASS $((SECONDS - t0)) "cargo check --workspace --all-targets ok ($compile_why)"
		else
			err=$(printf '%s\n' "$comp_out" | grep -E '^error' | head -3 | paste -sd '; ' -)
			[ -n "$err" ] || err=$(printf '%s\n' "$comp_out" | tail -3 | paste -sd '; ' -)
			report compile FAIL $((SECONDS - t0)) "$err ($compile_why)"
		fi
	fi
fi

# 13. bench (--bench)
if [ "$bench" = 1 ]; then
	t0=$SECONDS
	if [ ! -f tools/bench/regress.py ]; then
		report bench SKIP $((SECONDS - t0)) "tools/bench/regress.py absent"
	else
		bench_json="$TMP_DIR/bench.json"
		bench_args=(--report --json "$bench_json")
		# Include uncommitted changes to benchmarked paths instead of letting --changed-since skip them.
		wt_bench=$(python3 - "$changed_file" <<'PY'
import os, sys
sys.path.insert(0, os.path.abspath("tools/bench"))
import paths
with open(sys.argv[1]) as fh:
    files = [p.strip() for p in fh if p.strip()]
try:
    prefs = paths.prefixes(paths.load_meta())
    print("1" if paths.touched(files, prefs) else "0")
except Exception:
    print("1")
PY
		)
		if [ "$wt_bench" = "0" ] && [ -n "${base_sha:-}" ]; then
			bench_args+=(--changed-since "$base_sha")
		fi
		bench_rc=0
		bench_out=$(nice -n 19 env CARGO_BUILD_JOBS="$JOBS" python3 tools/bench/regress.py "${bench_args[@]}" 2>&1) || bench_rc=$?
		if [ "$bench_rc" -ne 0 ]; then
			report bench FAIL $((SECONDS - t0)) "$(printf '%s\n' "$bench_out" | tail -3 | paste -sd '; ' -)"
		elif [ ! -f "$bench_json" ]; then
			skip=$(printf '%s\n' "$bench_out" | grep -m1 '^bench-regress: SKIP' || printf 'skipped')
			report bench SKIP $((SECONDS - t0)) "$skip"
		else
			bcheck=$(python3 - "$bench_json" "$BENCH_BUDGET" <<'PY'
import json, sys
doc = json.load(open(sys.argv[1]))
budget = float(sys.argv[2])
verdicts = doc.get("verdicts", [])
over = []
errs = []
for v in verdicts:
    d = v.get("delta_pct")
    if d is not None and d > budget:
        over.append(f"{v['row']} {d:+.2f}%")
    elif v.get("verdict") in ("error", "missing", "no baseline"):
        errs.append(f"{v['row']} ({v['verdict']})")
if over or errs:
    parts = []
    if over:
        parts.append(f"over +{budget:.2f}%: " + ", ".join(over))
    if errs:
        parts.append("errors: " + ", ".join(errs))
    print("FAIL\t" + "; ".join(parts))
else:
    worst = max((v["delta_pct"] for v in verdicts if v.get("delta_pct") is not None), default=0.0)
    print(f"PASS\t{len(verdicts)} rows within +{budget:.2f}% (max {worst:+.2f}%)")
PY
			)
			b_status=${bcheck%%$'\t'*}
			b_msg=${bcheck#*$'\t'}
			report bench "$b_status" $((SECONDS - t0)) "$b_msg"
		fi
	fi
fi

total=$((SECONDS - t_all))
for o in ${OVERRIDES[@]+"${OVERRIDES[@]}"}; do
	echo "preflight: $o"
done
if [ "${#FAILS[@]}" -gt 0 ]; then
	echo "preflight: FAIL (${FAILS[*]}) (${total}s)"
	exit 1
fi
if [ "${#WARNS[@]}" -gt 0 ]; then
	echo "preflight: PASS with warnings (${WARNS[*]}) (${total}s)"
	exit 0
fi
echo "preflight: PASS (${total}s)"
exit 0
