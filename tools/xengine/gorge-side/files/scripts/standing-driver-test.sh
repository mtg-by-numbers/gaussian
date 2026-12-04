#!/usr/bin/env bash
# standing-driver-test.sh: unit tests for standing-driver.sh. Builds nothing: a fake
# perf-compare-build.sh shim on temp git repositories checks the refusals (not a
# checkout, tracked changes, missing corpus), the stale-copy guard, the STAMP fields,
# the `current` link, `path`, and `check` passing then failing after a files-tree
# change. Also fails if a tracked file under tools/xengine/ names an old split binary.
# Temp files live under ~/.cache/gaussian/xengine (never /tmp) and are removed.
#
#   bash tools/xengine/gorge-side/files/scripts/standing-driver-test.sh

set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
VERB="$HERE/standing-driver.sh"
REAL=$(git -C "$HERE" rev-parse --show-toplevel)
FILES_REL=tools/xengine/gorge-side/files

fails=0
pass() { printf 'ok   %s\n' "$1"; }
fail() { printf 'FAIL %s\n' "$1" >&2; fails=$((fails + 1)); }
expect_ok() {
	local name=$1
	shift
	if "$@" >/dev/null 2>&1; then pass "$name"; else fail "$name"; fi
}
expect_err() {
	local name=$1 want=$2 errf
	shift 2
	errf="$T/err.txt"
	if "$@" >/dev/null 2>"$errf"; then
		fail "$name (succeeded)"
	elif grep -q -- "$want" "$errf"; then
		pass "$name"
	else
		fail "$name (stderr: $(head -1 "$errf"))"
	fi
}

base="${XDG_CACHE_HOME:-$HOME/.cache}/gaussian/xengine"
mkdir -p "$base"
T=$(mktemp -d "$base/standing-test.XXXXXX")
trap 'rm -rf "$T"' EXIT
export XE_DRIVER_ROOT="$T/root"

g() { git -c user.name=t -c user.email=t@example.invalid "$@"; }

# Fake gaussian: the gorge-side files, a shim build script, and the verb itself.
GX="$T/gaussian"
mkdir -p "$GX/$FILES_REL"/{internal/xcanon,cmd/enginebench,dirac/cmd/dpod,scripts}
printf 'package xcanon // new\n' > "$GX/$FILES_REL/internal/xcanon/xcanon.go"
printf 'package main // new canon\n' > "$GX/$FILES_REL/cmd/enginebench/canon.go"
printf 'package main // new main\n' > "$GX/$FILES_REL/cmd/enginebench/main.go"
printf 'package main // new dpod\n' > "$GX/$FILES_REL/dirac/cmd/dpod/canon.go"
cp "$VERB" "$GX/$FILES_REL/scripts/standing-driver.sh"
cat > "$GX/$FILES_REL/scripts/perf-compare-build.sh" <<'SH'
#!/usr/bin/env bash
# shim: records what was staged, writes a fake enginebench and manifest.
set -euo pipefail
REPO=$(cd "$(dirname "$0")/.." && pwd)
out=""
while [[ $# -gt 0 ]]; do
	case "$1" in --out) out=$2; shift 2 ;; --gaussian) shift 2 ;; *) exit 9 ;; esac
done
mkdir -p "$out"
cat "$REPO/cmd/enginebench/canon.go" "$REPO/cmd/enginebench/main.go" \
	"$REPO/dirac/cmd/dpod/canon.go" "$REPO/internal/xcanon/xcanon.go" > "$out/staged.txt"
printf '#!/bin/sh\necho "  -pay-min" >&2\n' > "$out/enginebench"
chmod +x "$out/enginebench"
printf '{"engines": {}}\n' > "$out/manifest.json"
SH
(cd "$GX" && g init -q && g add -A && g commit -q -m init)
GVERB="$GX/$FILES_REL/scripts/standing-driver.sh"

# Fake gorge: a tracked enginebench main, a stale untracked canon.go, a corpus.
GO="$T/gorge"
mkdir -p "$GO/cmd/enginebench" "$GO/dirac/cmd/dpod" "$GO/scripts" "$GO/.cards/cardsfolder"
printf 'package main // gorge main\n' > "$GO/cmd/enginebench/main.go"
printf 'package main\n' > "$GO/dirac/cmd/dpod/main.go"
printf '#!/bin/sh\n' > "$GO/scripts/keep.sh"
printf '.cards/\n' > "$GO/.gitignore"
(cd "$GO" && g init -q && g add -A && g commit -q -m init)
printf 'package main // STALE canon\n' > "$GO/cmd/enginebench/canon.go"

# Refusals.
mkdir -p "$T/notgit"
expect_err "refuses a directory that is not a checkout" "not a git checkout" bash "$GVERB" build --gorge "$T/notgit"
printf '// edit\n' >> "$GO/cmd/enginebench/main.go"
expect_err "refuses tracked changes" "tracked changes" bash "$GVERB" build --gorge "$GO"
(cd "$GO" && git restore cmd/enginebench/main.go)
mv "$GO/.cards" "$GO/.cards-off"
expect_err "refuses a missing corpus" "cardsfolder is missing" bash "$GVERB" build --gorge "$GO"
mv "$GO/.cards-off" "$GO/.cards"
expect_err "build needs --gorge" "--gorge DIR is required" bash "$GVERB" build
expect_err "path with no driver" "is absent" bash "$GVERB" path
expect_err "refuses an --out under /tmp" "never be under /tmp" bash "$GVERB" build --gorge "$GO" --out /tmp/x

# A build.
if bash "$GVERB" build --gorge "$GO" > "$T/build.out" 2>&1; then pass "build succeeds"; else fail "build succeeds ($(tail -1 "$T/build.out"))"; fi
gx_sha=$(git -C "$GX" rev-parse HEAD)
go_sha=$(git -C "$GO" rev-parse HEAD)
d="$XE_DRIVER_ROOT/${gx_sha:0:10}-${go_sha:0:10}"
stamp="$d/STAMP"
if [[ -f "$stamp" ]]; then pass "STAMP written in the default directory"; else fail "STAMP written in the default directory"; fi
if grep -qx "gorge-commit: $go_sha" "$stamp" 2>/dev/null; then pass "STAMP gorge commit"; else fail "STAMP gorge commit"; fi
if grep -qx "gaussian-commit: $gx_sha" "$stamp" 2>/dev/null; then pass "STAMP gaussian commit"; else fail "STAMP gaussian commit"; fi
if grep -qx "files-tree: $(git -C "$GX" rev-parse HEAD:$FILES_REL)" "$stamp" 2>/dev/null; then pass "STAMP files tree"; else fail "STAMP files tree"; fi
if grep -qx "enginebench-sha256: $(sha256sum "$d/enginebench" | cut -d' ' -f1)" "$stamp" 2>/dev/null; then pass "STAMP sha256"; else fail "STAMP sha256"; fi
if grep -q '^go: ' "$stamp" 2>/dev/null && grep -q '^built: ' "$stamp"; then pass "STAMP go and date"; else fail "STAMP go and date"; fi
if grep -qx 'payment-min: yes' "$stamp" 2>/dev/null; then pass "STAMP payment-min"; else fail "STAMP payment-min"; fi
if grep -q 'new canon' "$d/staged.txt" 2>/dev/null && ! grep -q STALE "$d/staged.txt"; then pass "stale copy replaced before the build"; else fail "stale copy replaced before the build"; fi
if grep -q 'new main' "$d/staged.txt" 2>/dev/null; then pass "tracked driver file overwritten"; else fail "tracked driver file overwritten"; fi
if [[ -L "$XE_DRIVER_ROOT/current" && "$(readlink -f "$XE_DRIVER_ROOT/current")" == "$(readlink -f "$d")" ]]; then pass "current link"; else fail "current link"; fi
if git -C "$GO" diff --quiet HEAD -- && [[ ! -e "$GO/internal/xcanon" && ! -e "$GO/scripts/perf-compare-build.sh" && ! -e "$GO/cmd/enginebench/canon.go" ]]; then pass "gorge checkout clean after the build"; else fail "gorge checkout clean after the build"; fi
if [[ "$(bash "$GVERB" path 2>/dev/null)" == "$(readlink -f "$d")" ]]; then pass "path names the driver"; else fail "path names the driver"; fi

# A second build replaces the link (onto the symlink, never into the directory).
o2="$T/root/second"
expect_ok "second build with --out" bash "$GVERB" build --gorge "$GO" --out "$o2"
if [[ "$(readlink -f "$XE_DRIVER_ROOT/current")" == "$(readlink -f "$o2")" && ! -e "$d/second" && ! -e "$o2/$(basename "$o2")" ]]; then pass "current moved to the second build"; else fail "current moved to the second build"; fi

# check: current, then stale after a files-tree change.
expect_ok "check passes at the build's files tree" bash "$GVERB" check
printf '// changed\n' >> "$GX/$FILES_REL/cmd/enginebench/canon.go"
(cd "$GX" && g commit -q -am change)
expect_err "check fails after a files-tree change" "stale" bash "$GVERB" check
rm "$o2/STAMP"
expect_err "path fails without a STAMP" "has no STAMP" bash "$GVERB" path

# Old split binaries are not named by any tracked file under tools/xengine/.
stale=$(git -C "$REAL" grep -l -E 'xpar4-bin|xpar5-bin|enginebench-ls|enginebench-min' -- tools/xengine/ ':!*standing-driver-test.sh' || true)
if [[ -z "$stale" ]]; then pass "no tracked file names an old split binary"; else fail "old split binary named in: $stale"; fi

if [[ $fails -gt 0 ]]; then
	printf 'standing-driver-test: %d failed\n' "$fails" >&2
	exit 1
fi
printf 'standing-driver-test: PASS\n'
