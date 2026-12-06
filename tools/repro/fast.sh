#!/usr/bin/env bash
# fast.sh [--mode pgo|pgo-native|release|native] [--bin play|gx-bench] [--out DIR] [--check] [--dry-run]
#
# The fastest `play` binary this commit builds (`--bin play` of gx-bench), in one of four modes:
#   pgo         the release profile (fat LTO, one codegen unit) plus profile-guided optimisation, trained by
#               runs/pgo/train-*.toml: two-seat R/G mirror and FDN pair A, four-seat Commander under both
#               policies. The default. Measured at 1958b659f: 23 to 32% more games a core-second than release.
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
# --check plays runs/pgo/check-*.toml with the plain release binary and with this one, and fails unless the
# row files are byte-identical: the same games, decision for decision.
# --dry-run prints the commands and runs none.
# The binary lands in ~/.cache/gaussian/repro/<sha>/fast-<mode>/play (gx-bench: fast-gx-bench-<mode>/gx-bench; or --out DIR). Cargo runs at nice -n 19
# with the job budget (GX_JOBS, else CARGO_BUILD_JOBS, else tools/lib/jobs.sh). The last line is
#   fast: PATH (MODE) at SHA[, same games as release]
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
mode=pgo bin=play out="" check=0 dry=0
while [ $# -gt 0 ]; do
  case $1 in
    --mode) mode=${2:-}; shift 2 ;; --bin) bin=${2:-}; shift 2 ;; --out) out=${2:-}; shift 2 ;;
    --check) check=1; shift ;; --dry-run) dry=1; shift ;;
    -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
    *) echo "fast: unknown argument $1" >&2; exit 2 ;;
  esac
done
case $mode in pgo|pgo-native|release|native) ;; *) echo "fast: --mode is pgo, pgo-native, release or native" >&2; exit 2 ;; esac
case $bin in play|gx-bench) ;; *) echo "fast: --bin is play or gx-bench" >&2; exit 2 ;; esac
[ "$bin" = play ] || [ "$check" = 0 ] || { echo "fast: --check plays run files, so it needs --bin play" >&2; exit 2; }
id=fast-$mode; [ "$bin" = play ] || id=fast-$bin-$mode
sha=$(git -C "$ROOT" rev-parse --short=10 HEAD)
[ -n "$out" ] || out=$HOME/.cache/gaussian/repro/$sha/$id
. "$ROOT/tools/lib/jobs.sh"
jobs=$(gx_jobs)
decks=$ROOT/crates/gx-bench/tests/fdn1v1
run() { if [ "$dry" = 1 ]; then printf '+ %s\n' "$*" >&2; else "$@"; fi; }
# cargo_build TARGET_DIR EXTRA_RUSTFLAGS: the chosen binary (the check's release build is always play) in the release profile.
cargo_build() {
  run env CARGO_TARGET_DIR="$1" RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$2" \
    CARGO_BUILD_JOBS="$jobs" nice -n 19 cargo build -q --release --manifest-path "$ROOT/Cargo.toml" \
    -p gx-bench --bin "${3:-$bin}"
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
    if [ "$bin" = play ]; then
      for f in "$ROOT"/runs/pgo/train-*.toml; do
        echo "fast: training on ${f#"$ROOT"/}" >&2
        run env GX_DECKS_DIR="$decks" "$gen" "$f" >/dev/null
      done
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
  cargo_build "$ROOT/target" "" play
  work=$ROOT/.spike/repro/fast; run mkdir -p "$work"
  for f in "$ROOT"/runs/pgo/check-*.toml; do
    n=$(basename "$f" .toml)
    for b in release "$mode"; do
      bin=$ROOT/target/release/play; [ "$b" = release ] || bin=$out/play
      if [ "$dry" = 1 ]; then printf '+ play %s > %s\n' "${f#"$ROOT"/}" "$work/$n-$b.jsonl" >&2; continue; fi
      sed "s#^out = .*#out = \"$work/$n-$b.jsonl\"#" "$f" > "$work/$n-$b.toml"
      GX_DECKS_DIR="$decks" "$bin" "$work/$n-$b.toml" >/dev/null
    done
    [ "$dry" = 1 ] || cmp -s "$work/$n-release.jsonl" "$work/$n-$mode.jsonl" \
      || { echo "fast: GAMES DIFFER on ${f#"$ROOT"/}: $work/$n-release.jsonl vs $work/$n-$mode.jsonl"; exit 1; }
  done
  verdict="$verdict, same games as release"
fi
echo "$verdict"
