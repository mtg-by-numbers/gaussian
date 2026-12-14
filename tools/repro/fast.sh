#!/usr/bin/env bash
# fast.sh [--mode pgo|pgo-native|release|native] [--bin pair|gx-bench] [--out DIR] [--check] [--dry-run]
#
# The fastest `pair` binary this commit builds (`--bin pair` of gx-run), in one of four modes:
#   pgo         the release profile (fat LTO, one codegen unit) plus profile-guided optimisation, trained by
#               `pair` games (seeds 9001 on): four-seat and two-seat fixed Commander, four-seat random. The
#               default. Measured with the old `play` runner at 1958b659f: 23 to 32% more games a core-second than release.
#   pgo-native  pgo plus -C target-cpu=native: about 3% fewer instructions and no fewer cycles where measured;
#               the binary runs only on CPUs like this one.
#   release     the plain release profile, as `cargo build --release`.
#   native      release plus -C target-cpu=native.
# The training plays its own seeds (9001 on, never the bench's) and takes seconds; the two extra release
# builds are the cost. The profile is made at build time under target/fast-pgo and never committed: it goes
# stale with every change. A profile trained on two-seat games alone made four-seat games slower, so the
# training covers every kind of game the binary will play.
# --bin gx-bench builds the bench binary instead (a throughput build, not the gate, whose rows stay on
#   release): the same modes, trained on `--random-game 1 300` and `real_cmdr_whole 300 4`; no --check.
# --check plays the same games with `--record` under the plain release binary and under this one, and fails
# unless the gxgame files are byte-identical: the same games, decision for decision.
# --dry-run prints the commands and runs none.
# The binary lands in ~/.cache/gaussian/repro/<sha>/fast-<mode>/pair (gx-bench: fast-gx-bench-<mode>/gx-bench; or --out DIR). Cargo runs at nice -n 19
# with the job budget (GX_JOBS, else CARGO_BUILD_JOBS, else tools/lib/jobs.sh). The last line is
#   fast: PATH (MODE) at SHA[, same games as release]
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"
mode=pgo bin=pair out="" check=0 dry=0
while [ $# -gt 0 ]; do
  case $1 in
    --mode) mode=${2:-}; shift 2 ;; --bin) bin=${2:-}; shift 2 ;; --out) out=${2:-}; shift 2 ;;
    --check) check=1; shift ;; --dry-run) dry=1; shift ;;
    -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
    *) echo "fast: unknown argument $1" >&2; exit 2 ;;
  esac
done
case $mode in pgo|pgo-native|release|native) ;; *) echo "fast: --mode is pgo, pgo-native, release or native" >&2; exit 2 ;; esac
case $bin in pair|gx-bench) ;; *) echo "fast: --bin is pair or gx-bench" >&2; exit 2 ;; esac
[ "$bin" = pair ] || [ "$check" = 0 ] || { echo "fast: --check plays pair games, so it needs --bin pair" >&2; exit 2; }
id=fast-$mode; [ "$bin" = pair ] || id=fast-$bin-$mode
sha=$(git -C "$ROOT" rev-parse --short=10 HEAD)
[ -n "$out" ] || out=$HOME/.cache/gaussian/repro/$sha/$id
. "$ROOT/tools/lib/jobs.sh"
jobs=$(gx_jobs)
# The games `pair` plays to train and to check: --seats lines, then the seeds. Training seeds are never the bench's.
games=("--seats fixed-commander,fixed-commander,fixed-commander,fixed-commander" "--seats fixed-commander,fixed-commander --game-seats 2" "--seats random,random,random,random")
run() { if [ "$dry" = 1 ]; then printf '+ %s\n' "$*" >&2; else "$@"; fi; }
quiet() { if [ "$dry" = 1 ]; then run "$@"; else "$@" >/dev/null 2>&1; fi; }
# pair_run BIN SEEDS DIR [rec]: every game of `games`; results DIR/N.json (pair writes under target/ only), with
# `rec` each game as a gxgame file in DIR/rec, named by the result.
pair_run() {
  local i=0 g
  for g in "${games[@]}"; do
    # shellcheck disable=SC2086
    quiet "$1" $g --seeds "$2" --commit "$sha" --out "$3/$i.json" ${4:+--record "$3/rec"}
    i=$((i + 1))
  done
}
# cargo_build TARGET_DIR EXTRA_RUSTFLAGS: the chosen binary (the check's release build is always pair) in the release profile.
cargo_build() {
  run env CARGO_TARGET_DIR="$1" RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$2" \
    CARGO_BUILD_JOBS="$jobs" nice -n 19 cargo build -q --release --manifest-path "$ROOT/Cargo.toml" \
    -p "$([ "${3:-$bin}" = pair ] && echo gx-run || echo gx-bench)" --bin "${3:-$bin}"
}
[ "$dry" = 1 ] || [ -e "$ROOT/.cards/oracle-grammar" ] || bash "$ROOT/tools/cards/fetch.sh" >/dev/null
native=""; case $mode in *native) native="-C target-cpu=native" ;; esac
tgt=$ROOT/target/$id
case $mode in
  release|native) cargo_build "$tgt" "$native" ;;
  pgo|pgo-native)
    prof=$ROOT/target/fast-pgo/profile
    run rm -rf "$prof"; run mkdir -p "$prof/raw"
    echo "fast: instrumented build" >&2
    cargo_build "$ROOT/target/fast-pgo-gen" "-C profile-generate=$prof/raw"
    gen=$ROOT/target/fast-pgo-gen/release/$bin
    if [ "$bin" = pair ]; then
      echo "fast: training on pair games" >&2
      run mkdir -p "$ROOT/target/fast-train"
      pair_run "$gen" 9001..9100 target/fast-train
    else
      echo "fast: training on gx-bench games" >&2
      run "$gen" --random-game 1 300 >/dev/null
      run "$gen" real_cmdr_whole 300 4 >/dev/null
    fi
    if [ "$dry" = 1 ]; then pd=llvm-profdata; else
      host=$(cd "$ROOT" && rustc -vV | sed -n 's/^host: //p')
      pd=$(cd "$ROOT" && rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata
      if [ ! -x "$pd" ]; then
        echo "fast: adding the llvm-tools component to the pinned toolchain (llvm-profdata)" >&2
        (cd "$ROOT" && rustup component add llvm-tools >&2)
      fi
    fi
    run "$pd" merge -o "$prof/merged.profdata" "$prof/raw"
    echo "fast: optimised build" >&2
    cargo_build "$tgt" "-C profile-use=$prof/merged.profdata${native:+ $native}" ;;
esac
run mkdir -p "$out"
run cp "$tgt/release/$bin" "$out/$bin"
verdict="fast: $out/$bin ($mode) at $sha"
if [ "$check" = 1 ]; then
  echo "fast: release build for the check" >&2
  cargo_build "$ROOT/target" "" pair
  run mkdir -p "$ROOT/target/fast-check"
  for b in release "$mode"; do
    bin=$ROOT/target/release/pair; [ "$b" = release ] || bin=$out/pair
    run rm -rf "$ROOT/target/fast-check/$b"
    pair_run "$bin" 9001..9004 "target/fast-check/$b" rec
  done
  [ "$dry" = 1 ] || diff -rq "$ROOT/target/fast-check/release/rec" "$ROOT/target/fast-check/$mode/rec" >/dev/null \
    || { echo "fast: GAMES DIFFER: target/fast-check/release vs target/fast-check/$mode"; exit 1; }
  verdict="$verdict, same games as release"
fi
echo "$verdict"
