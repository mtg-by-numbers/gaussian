#!/usr/bin/env bash
# shellcheck disable=SC2024,SC2054,SC2086  # redirects are meant for this shell; "-x," is perf's separator; $m is one word
# Runs as the sandboxed user ($XENG_USER, default xeng). eb-run-in.sh ENGINE MEASURE OUTNAME -- ARGS...
#   ENGINE: cantrip-own | cantrip-lto | mk ; MEASURE: perf (instructions:u) | time (/usr/bin/time -v) | cg (Callgrind,
#   engine frame xe_engine_step only) | cgall (Callgrind, whole process) | plain
# Inputs live in ~/eb1219/in (decks dirs, start files), shown to the engine as /tmp/in (read-only);
# outputs go to ~/eb1219/out/OUTNAME.{stdout,stderr,perf,time}. The engine runs inside bwrap: no network,
# /home hidden, single process, nice 10.
set -euo pipefail
H=$(getent passwd "$(id -un)" | cut -d: -f6); B=$H/eb1219; ENG=$1; M=$2; N=$3; shift 4
case "$ENG" in
cantrip-own) BIN=$H/cb1219/target/release/examples/xengine ;;
cantrip-lto) BIN=$H/cb1219/target-lto/release/examples/xengine ;;
mk) BIN=$H/mk/target/release/examples/gx_uniform_games ;;
*) echo "bad engine" >&2; exit 2 ;;
esac
mkdir -p "$B/out"
pre=()
case "$M" in
perf) pre=(perf stat -x, -e instructions:u -o "/tmp/out/$N.perf") ;;
time) pre=(/usr/bin/time -v -o "/tmp/out/$N.time") ;;
cg) pre=(valgrind --tool=callgrind "--toggle-collect=*xe_engine_step*" "--callgrind-out-file=/tmp/out/$N.cg") ;;
cgall) pre=(valgrind --tool=callgrind "--callgrind-out-file=/tmp/out/$N.cg") ;;
plain) ;;
esac
bwrap --ro-bind / / --tmpfs /home --tmpfs /tmp --ro-bind "$BIN" /tmp/bin/engine --ro-bind "$B/in" /tmp/in --bind "$B/out" /tmp/out \
  --dev /dev --proc /proc --unshare-net --unshare-pid --unshare-ipc --die-with-parent --new-session --chdir /tmp/out \
  env XENGINE_ENGINE_COMMIT="${XENGINE_ENGINE_COMMIT:-unknown}" XENGINE_START_SHA256="${XENGINE_START_SHA256:-unknown}" \
  nice -n 15 "${pre[@]}" /tmp/bin/engine "$@" > "$B/out/$N.stdout" 2> "$B/out/$N.stderr"
