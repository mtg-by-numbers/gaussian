#!/usr/bin/env bash
# shellcheck disable=SC2024,SC2054,SC2086  # redirects are meant for this shell; "-x," is perf's separator; $m is one word
# measure.sh: load-independent instruction counts (perf stat instructions:u) and peak memory (/usr/bin/time -v) for
# gaussian, cantrip and mtg-kernel, two seats, one process, single-threaded, nice 10. 2026-12-19.
# Third-party engines run only as the user xeng inside bwrap (driver/eb-run-in.sh, installed in its home). Per game = (I(G2) - I(G1)) / (G2 - G1),
# so start-up (gaussian reads its whole card release) cancels. A warm-up run comes first and is discarded.
set -euo pipefail
E=$(cd "$(dirname "$0")" && pwd); O=$E/logs; mkdir -p "$O"
XENG_USER=${XENG_USER:-xeng}; XH=$(getent passwd "$XENG_USER" | cut -d: -f6); X=$XH/eb1219   # the sandboxed user, its home, its work dir
GX=${GX_BIN:-$E/gx-target/release/xengine}   # gaussian's xengine binary: a release build of the repository head
export GX_ORACLE_DIR=${GX_ORACLE_DIR:?set GX_ORACLE_DIR to the linked card-data release (tools/cards/fetch.sh)}
G1=${G1:-100}; G2=${G2:-300}; REPS=${REPS:-2}
log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" | tee -a "$O/measure.log"; }
xin() { sudo -n -u "$XENG_USER" bash -c "mkdir -p $X/in/$2 && cat > $X/in/$2/$3" < "$1"; }  # copy an input file into xeng's in/
xout() { sudo -n -u "$XENG_USER" cat "$X/out/$1"; }
gx() { # gx MEASURE NAME ARGS...
  local m=$1 n=$2; shift 2; local pre=()
  case $m in perf) pre=(perf stat -x, -e instructions:u -o "$O/$n.perf");; time) pre=(/usr/bin/time -v -o "$O/$n.time");; esac
  nice -n 15 "${pre[@]}" "$GX" "$@" > "$O/$n.stdout" 2> "$O/$n.stderr"
}
tp() { # tp ENGINE MEASURE NAME ARGS...: run as xeng, then copy its outputs here
  local e=$1 m=$2 n=$3; shift 3
  sudo -n -u "$XENG_USER" env XENGINE_ENGINE_COMMIT="${CANTRIP_COMMIT:-unknown}" XENGINE_START_SHA256="${SS:-unknown}" "$XH"/eb-run-in.sh "$e" "$m" "$n" -- "$@" || echo "rc=$? $n" >> "$O/measure.log"
  for s in stdout stderr perf time; do xout "$n.$s" > "$O/$n.$s" 2>/dev/null || rm -f "$O/$n.$s"; done
}
{ uptime; grep -m1 'model name' /proc/cpuinfo; nproc; perf --version; valgrind --version; } > "$O/host.txt"
log "start; host load $(cut -d' ' -f1-3 /proc/loadavg) (instruction counts do not depend on it; no wall-clock taken)"
for pair in ${PAIRS-pairA burnsub burn}; do
  TPS=(cantrip-own cantrip-lto); [ "$pair" = burn ] && TPS=()   # cantrip lacks one card of the exact list
  D=$E/in/$pair; [ -d "$D" ] || { echo "measure.sh: no $D (see README, What is not here: decklists are supplied outside the repository)" >&2; exit 2; }
  for f in "$D"/*.txt; do xin "$f" "$pair" "$(basename "$f")"; done
  gx plain "$pair.gx.check" --check --decks "$D" || true
  tp cantrip-own plain "$pair.tp.check" --check --seats 2 --decks "/tmp/in/$pair"
  # gaussian deals G2 games and writes the start lines and its trace; cantrip plays the same start lines
  head -n "$G2" "$E/in/seeds.txt" > "$O/$pair.seeds.$G2"; head -n "$G1" "$E/in/seeds.txt" > "$O/$pair.seeds.$G1"
  gx plain "$pair.gx.deal" --seats 2 --decks "$D" --games "$G2" --seed-list "$O/$pair.seeds.$G2" --policy canon-random \
     --start-out "$O/$pair.start.jsonl" --trace "$O/$pair.gx.trace"
  SS=$(sha256sum "$O/$pair.start.jsonl" | cut -d' ' -f1); echo "$SS" > "$O/$pair.start.sha256"
  xin "$O/$pair.start.jsonl" "$pair" start.jsonl
  [ "$pair" = burn ] || tp cantrip-own plain "$pair.tp.trace" --decks "/tmp/in/$pair" --start "/tmp/in/$pair/start.jsonl" --policy canon-random --trace /tmp/out/"$pair".tp.trace
  sudo -n -u "$XENG_USER" cat "$X/out/$pair.tp.trace" > "$O/$pair.tp.trace" || true
  for G in "$G1" "$G2"; do
    for r in w $(seq 1 "$REPS"); do
      m=perf; [ "$r" = w ] && m=plain
      gx $m "$pair.gx.G$G.r$r" --seats 2 --decks "$D" --games "$G" --seed-list "$O/$pair.seeds.$G" --policy canon-random
      for e in "${TPS[@]}"; do
        tp $e $m "$pair.$e.G$G.r$r" --decks "/tmp/in/$pair" --start "/tmp/in/$pair/start.jsonl" --games "$G" --policy canon-random
      done
    done
  done
  gx time "$pair.gx.G$G2.mem" --seats 2 --decks "$D" --games "$G2" --seed-list "$O/$pair.seeds.$G2" --policy canon-random
  for e in "${TPS[@]}"; do
    tp $e time "$pair.$e.G$G2.mem" --decks "/tmp/in/$pair" --start "/tmp/in/$pair/start.jsonl" --games "$G2" --policy canon-random
  done
  log "done $pair"
done
# mtg-kernel: its own Burn mirror (its catalog decks only), its own shuffle, a seeded uniform draw over its legal actions
for lane in ${MKLANES-fast full}; do
  for G in "$G1" "$G2"; do
    for r in w $(seq 1 "$REPS"); do
      m=perf; [ "$r" = w ] && m=plain
      tp mk $m "burn.mk-$lane.G$G.r$r" --lane "$lane" --decks Burn,Burn --games "$G" --seed 1
    done
  done
  tp mk time "burn.mk-$lane.G$G2.mem" --lane "$lane" --decks Burn,Burn --games "$G2" --seed 1
done
log "end; host load $(cut -d' ' -f1-3 /proc/loadavg)"
