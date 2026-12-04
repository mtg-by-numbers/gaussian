#!/usr/bin/env bash
# standing-driver.sh: build, find and check the standing gorge driver for cross-engine runs.
#
#   standing-driver.sh build --gorge DIR [--gaussian DIR] [--out DIR]
#   standing-driver.sh path
#   standing-driver.sh check [--gaussian DIR]
#
# build: DIR is a gorge git checkout with no tracked changes and its corpus linked
#   (DIR/.cards/cardsfolder). The verb copies this gaussian tree's gorge-side files
#   (files/internal/xcanon, files/cmd/enginebench, files/dirac/cmd/dpod) over DIR itself,
#   so a reused checkout never keeps stale copies, copies perf-compare-build.sh into
#   DIR/scripts/ (its REPO resolves to the script's parent) and runs it. Afterwards the
#   staged copies are taken back out of DIR, so the next build sees a clean checkout.
#   Writes STAMP beside the binaries (gorge commit, gaussian commit, the tree id of
#   tools/xengine/gorge-side/files, sha256 of enginebench, Go version, build date,
#   `payment-min: yes` when enginebench lists -pay-min) and points the `current` link
#   at the new directory. Default --out: ROOT/<gaussian short sha>-<gorge short sha>.
# path: prints ROOT/current's directory; non-zero when the link or its STAMP is absent.
# check: non-zero when STAMP's files tree differs from HEAD:tools/xengine/gorge-side/files
#   of the gaussian checkout (the driver is older than that checkout's gorge-side files).
#
# ROOT is ~/.cache/gaussian/xengine/driver (XE_DRIVER_ROOT overrides it, for tests).
# XE_BUILD_SCRIPT overrides the build script that is copied (tests only). Never writes
# under /tmp.

set -euo pipefail

FILES_REL=tools/xengine/gorge-side/files
ROOT=${XE_DRIVER_ROOT:-$HOME/.cache/gaussian/xengine/driver}
export PATH="$HOME/.cargo/bin:/usr/local/go/bin:$PATH"

die() {
	printf 'standing-driver: %s\n' "$*" >&2
	exit 1
}

no_tmp() {
	case "$1" in /tmp | /tmp/*) die "$2 must never be under /tmp ($1)" ;; esac
}

self_gaussian() {
	git -C "$(dirname "$0")" rev-parse --show-toplevel
}

# The staged copies: every file of files/<dir> lands in DIR/<dir>.
STAGED_DIRS=(internal/xcanon cmd/enginebench dirac/cmd/dpod)

stage() {
	local gx=$1 gorge=$2 d
	for d in "${STAGED_DIRS[@]}"; do
		[[ -d "$gx/$FILES_REL/$d" ]] || continue
		mkdir -p "$gorge/$d"
		cp "$gx/$FILES_REL/$d"/*.go "$gorge/$d/"
	done
}

# Put DIR back: tracked files to HEAD, files the verb added removed.
unstage() {
	local gorge=$1 d f
	for d in "${STAGED_DIRS[@]}" scripts; do
		[[ -e "$gorge/$d" ]] || continue
		git -C "$gorge" ls-files --others --exclude-standard -z -- "$d" |
			while IFS= read -r -d '' f; do rm -f "$gorge/$f"; done
		if git -C "$gorge" ls-files --error-unmatch -- "$d" >/dev/null 2>&1; then
			git -C "$gorge" restore --source=HEAD --worktree -- "$d"
		fi
	done
	rmdir "$gorge/internal/xcanon" 2>/dev/null || true
}

cmd_build() {
	local gorge="" gx="" out=""
	while [[ $# -gt 0 ]]; do
		case "$1" in
			--gorge) gorge=$2; shift 2 ;;
			--gaussian) gx=$2; shift 2 ;;
			--out) out=$2; shift 2 ;;
			*) die "build: unknown argument: $1" ;;
		esac
	done
	[[ -n "$gorge" ]] || die "build: --gorge DIR is required"
	gorge=$(realpath "$gorge")
	[[ -n "$gx" ]] || gx=$(self_gaussian)
	gx=$(realpath "$gx")
	git -C "$gorge" rev-parse --git-dir >/dev/null 2>&1 || die "$gorge is not a git checkout"
	git -C "$gorge" diff --quiet HEAD -- || die "$gorge has tracked changes; use a fresh worktree of gorge origin/main"
	[[ -d "$gorge/.cards/cardsfolder" ]] || die "$gorge/.cards/cardsfolder is missing (scripts/link-cards.sh)"
	[[ -d "$gx/$FILES_REL" ]] || die "$gx has no $FILES_REL"
	local script=${XE_BUILD_SCRIPT:-$gx/$FILES_REL/scripts/perf-compare-build.sh}
	[[ -f "$script" ]] || die "build script missing: $script"

	local gorge_sha gx_sha tree
	gorge_sha=$(git -C "$gorge" rev-parse HEAD)
	gx_sha=$(git -C "$gx" rev-parse HEAD)
	tree=$(git -C "$gx" rev-parse "HEAD:$FILES_REL")
	[[ -n "$out" ]] || out="$ROOT/${gx_sha:0:10}-${gorge_sha:0:10}"
	out=$(realpath -m "$out")
	no_tmp "$out" --out
	no_tmp "$ROOT" "the driver root"
	mkdir -p "$out" "$ROOT"

	trap 'unstage "$gorge"' EXIT
	stage "$gx" "$gorge"
	mkdir -p "$gorge/scripts"
	cp "$script" "$gorge/scripts/perf-compare-build.sh"
	bash "$gorge/scripts/perf-compare-build.sh" --out "$out" --gaussian "$gx"
	unstage "$gorge"
	trap - EXIT

	[[ -x "$out/enginebench" ]] || die "build wrote no enginebench in $out"
	local paymin=no
	if "$out/enginebench" -h 2>&1 | grep -q -- '-pay-min'; then paymin=yes; fi
	{
		printf 'gorge-commit: %s\n' "$gorge_sha"
		printf 'gaussian-commit: %s\n' "$gx_sha"
		printf 'files-tree: %s\n' "$tree"
		printf 'enginebench-sha256: %s\n' "$(sha256sum "$out/enginebench" | cut -d' ' -f1)"
		printf 'go: %s\n' "$(go version 2>/dev/null || printf unknown)"
		printf 'built: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
		printf 'payment-min: %s\n' "$paymin"
	} > "$out/STAMP"
	if [[ -e "$ROOT/current" && ! -L "$ROOT/current" ]]; then
		die "$ROOT/current exists and is not a symlink; refusing to replace it"
	fi
	ln -sfn "$out" "$ROOT/current"
	printf 'standing-driver: %s\n' "$out"
	cat "$out/STAMP"
}

cmd_path() {
	[[ -L "$ROOT/current" ]] || die "no driver: $ROOT/current is absent (run build)"
	local d
	d=$(readlink -f "$ROOT/current")
	[[ -f "$d/STAMP" ]] || die "$d has no STAMP"
	printf '%s\n' "$d"
}

cmd_check() {
	local gx=""
	while [[ $# -gt 0 ]]; do
		case "$1" in
			--gaussian) gx=$2; shift 2 ;;
			*) die "check: unknown argument: $1" ;;
		esac
	done
	[[ -n "$gx" ]] || gx=$(self_gaussian)
	local d want have
	d=$(cmd_path)
	have=$(sed -n 's/^files-tree: //p' "$d/STAMP")
	want=$(git -C "$gx" rev-parse "HEAD:$FILES_REL")
	if [[ "$have" != "$want" ]]; then
		printf 'standing-driver: stale: driver files-tree %s, checkout %s\n' "$have" "$want" >&2
		exit 1
	fi
	printf 'standing-driver: current (files-tree %s)\n' "$have"
}

[[ $# -ge 1 ]] || die "usage: build --gorge DIR [--gaussian DIR] [--out DIR] | path | check [--gaussian DIR]"
verb=$1
shift
case "$verb" in
	build) cmd_build "$@" ;;
	path) cmd_path "$@" ;;
	check) cmd_check "$@" ;;
	*) die "unknown verb: $verb" ;;
esac
