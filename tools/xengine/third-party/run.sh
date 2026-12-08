#!/usr/bin/env bash
# Build and measure the third-party engine's own benchmark. Meant for a QUIET box.
#   run.sh CLONE_DIR OUT_DIR [CORE] [RUNS=5] [GAMES=256]      (SMOKE=1: build and one tiny run only)
# The driver is built and run only on the quarantine box (tools/xengine/README.md); set GAUSSIAN_DIR and
# THIRD_PARTY_EXAMPLES there to stage it (see stage_driver below; flags in tools/xengine/third-party/README.md).
# Refuses to start timed runs when 1-minute load per core exceeds 0.1 (override: ALLOW_LOADED=1,
# then every number is provisional and must be labelled NON-ISOLATED).
set -euo pipefail
# The engine is named only at run time: THIRD_PARTY_URL (clone URL) and THIRD_PARTY_PKG (bench
# package) come from the environment, else from local.env beside this script (sourced, untracked).
kept_url=${THIRD_PARTY_URL:-} kept_pkg=${THIRD_PARTY_PKG:-}
if [ -f "$(dirname "$0")/local.env" ]; then
  # shellcheck source=/dev/null
  . "$(dirname "$0")/local.env"
fi
THIRD_PARTY_URL=${kept_url:-${THIRD_PARTY_URL:-}} THIRD_PARTY_PKG=${kept_pkg:-${THIRD_PARTY_PKG:-}}
for v in THIRD_PARTY_URL THIRD_PARTY_PKG; do
  if [ -z "${!v}" ]; then
    echo "run.sh: $v is not set (environment or tools/xengine/third-party/local.env)" >&2
    exit 2
  fi
done
# Stage the driver: THIRD_PARTY_EXAMPLES (a directory in the clone's bench crate where its examples live; an
# assumption the quarantine run confirms) gets xengine.rs, canon_glue.rs, canon_choose.rs, canon_map.rs, xe_ops.rs and xe_files.rs from here and
# canon.rs, canon/, trace.rs and trace/ from the gaussian checkout GAUSSIAN_DIR, so both Rust engines compile one
# copy of the policy code. Unset: nothing is staged.
stage_driver() {
  local here gdir dst
  here=$(dirname "$(readlink -f "$0")")
  gdir=$(readlink -m "${GAUSSIAN_DIR:?GAUSSIAN_DIR (the gaussian checkout) is needed to stage the driver}")
  dst="$CLONE/${THIRD_PARTY_EXAMPLES:?}"
  mkdir -p "$dst/canon" "$dst/trace"
  cp "$here/xengine.rs" "$here/canon_glue.rs" "$here/canon_choose.rs" "$here/canon_map.rs" "$here/xe_ops.rs" "$here/xe_files.rs" "$dst/"
  cp "$gdir/crates/gx-oracle/src/canon.rs" "$gdir/crates/gx-oracle/src/trace.rs" "$dst/"
  cp "$gdir"/crates/gx-oracle/src/canon/*.rs "$dst/canon/"
  cp "$gdir"/crates/gx-oracle/src/trace/*.rs "$dst/trace/"
  echo "staged the driver and the canonical policy code in $dst"
}
CLONE=$(readlink -m "${1:?clone dir}"); OUT=$(readlink -m "${2:?out dir}")
CORE=${3:-$(( $(nproc) - 3 ))}; RUNS=${4:-5}; GAMES=${5:-256}
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=tools/lib/jobs.sh
. "$(dirname "$0")/../../lib/jobs.sh"
mkdir -p "$OUT"
[ -d "$CLONE/.git" ] || git clone --depth 1 "$THIRD_PARTY_URL" "$CLONE"
git -C "$CLONE" rev-parse HEAD > "$OUT/commit.txt"
if [ -n "${THIRD_PARTY_EXAMPLES:-}" ]; then stage_driver; fi
CARGO_BUILD_JOBS=$(gx_jobs)
export CARGO_HOME="${CARGO_HOME:-$CLONE.cargo-home}" CARGO_BUILD_JOBS
# The engine's cards crate overflows rustc's default stack in LLVM; a larger one is needed.
export RUST_MIN_STACK="${RUST_MIN_STACK:-536870912}"
(cd "$CLONE" && nice -n 19 cargo build --release --locked -p "$THIRD_PARTY_PKG")
BIN="$CLONE/target/release/$THIRD_PARTY_PKG"
{ grep -m1 'model name' /proc/cpuinfo; echo "cores: $(nproc)"; echo "pinned core: $CORE"; uptime; } > "$OUT/hw.txt"
if [ "${SMOKE:-0}" = 1 ]; then
  taskset -c "$CORE" "$BIN" --games 8 --copies 2 --forks > "$OUT/smoke.out"; echo "smoke ok: $OUT/smoke.out"; exit 0
fi
LOAD=$(cut -d' ' -f1 /proc/loadavg)
if ! awk -v l="$LOAD" -v n="$(nproc)" 'BEGIN{exit !(l/n <= 0.1)}'; then
  echo "load $LOAD on $(nproc) cores is above 0.1 per core: box is not quiet" >&2
  [ "${ALLOW_LOADED:-0}" = 1 ] || exit 3
  echo "NON-ISOLATED (loaded)" > "$OUT/NON-ISOLATED"
fi
uptime > "$OUT/load-before.txt"
taskset -c "$CORE" "$BIN" --games 16 --copies 4 >/dev/null     # untimed warm run
for i in $(seq 1 "$RUNS"); do
  taskset -c "$CORE" /usr/bin/time -v "$BIN" --games "$GAMES" --forks > "$OUT/run$i.out" 2> "$OUT/run$i.time"
done
"$BIN" --games "$GAMES" --scaling --copies 1 > "$OUT/scaling.out" 2>&1 || true   # unpinned, all cores
uptime > "$OUT/load-after.txt"
python3 -I "$(dirname "$0")/summarize.py" "$OUT" | tee "$OUT/summary.tsv"
