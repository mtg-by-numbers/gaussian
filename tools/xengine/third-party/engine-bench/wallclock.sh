#!/usr/bin/env bash
# shellcheck disable=SC2024,SC2054,SC2086  # redirects are meant for this shell; "-x," is perf's separator; $m is one word
# wallclock.sh: the wall-clock half of the 2026-12-19 engine comparison. Run it ONLY on a quiet box: it records the
# load check and refuses (exit 3) unless 1-minute load per core is under 0.1, before the runs and again after each round.
# Same binaries, decks, start lines and game counts as measure.sh (run measure.sh first: it writes logs/*.start.jsonl).
# Each engine pinned to one core (CORE), single-threaded; ROUNDS rounds, engine order rotated; per game =
# (elapsed(G2) - elapsed(G1)) / (G2 - G1); the drivers' own cpu_s (play loop) is kept as well. Median over rounds.
set -euo pipefail
E=$(cd "$(dirname "$0")" && pwd); O=$E/wall; mkdir -p "$O"; L=$E/logs
XENG_USER=${XENG_USER:-xeng}; XH=$(getent passwd "$XENG_USER" | cut -d: -f6); X=$XH/eb1219   # the sandboxed user, its home, its work dir
GX=${GX_BIN:-$E/gx-target/release/xengine}   # gaussian's xengine binary: a release build of the repository head
CORE=${CORE:-8}; ROUNDS=${ROUNDS:-6}; G1=${G1:-100}; G2=${G2:-300}; export GX_ORACLE_DIR=${GX_ORACLE_DIR:?set GX_ORACLE_DIR to the linked card-data release (tools/cards/fetch.sh)}
quiet() { # records the check; returns 1 when load per core is 0.1 or more
  python3 -I -c 'import os,sys,time; l=os.getloadavg()[0]; n=os.cpu_count(); q=l/n<0.1
print(time.strftime("%Y-%m-%dT%H:%M:%SZ",time.gmtime()), f"load1={l:.2f} cores={n} per_core={l/n:.4f}", "QUIET" if q else "LOADED"); sys.exit(0 if q else 1)' | tee -a "$O/load-checks.txt"
  return "${PIPESTATUS[0]}"
}
quiet || { echo "wallclock.sh: box is not quiet (load per core >= 0.1); no wall-clock numbers taken" >&2; exit 3; }
run() { # run ENGINE PAIR G ROUND
  local e=$1 p=$2 g=$3 r=$4 n="$2.$1.G$3.r$4"
  case $e in
  gx) taskset -c "$CORE" /usr/bin/time -v -o "$O/$n.time" "$GX" --seats 2 --decks "$E/in/$p" \
        --games "$g" --seed-list "$L/$p.seeds.$g" --policy canon-random > "$O/$n.stdout" ;;
  cantrip-own|cantrip-lto) sudo -n -u "$XENG_USER" taskset -c "$CORE" "$XH"/eb-run-in.sh "$e" time "$n" -- --decks "/tmp/in/$p" \
        --start "/tmp/in/$p/start.jsonl" --games "$g" --policy canon-random
      sudo -n -u "$XENG_USER" cat "$X/out/$n.time" > "$O/$n.time"; sudo -n -u "$XENG_USER" cat "$X/out/$n.stdout" > "$O/$n.stdout" ;;
  mk-fast|mk-full) sudo -n -u "$XENG_USER" taskset -c "$CORE" "$XH"/eb-run-in.sh mk time "$n" -- --lane "${e#mk-}" \
        --decks Burn,Burn --games "$g" --seed 1
      sudo -n -u "$XENG_USER" cat "$X/out/$n.time" > "$O/$n.time"; sudo -n -u "$XENG_USER" cat "$X/out/$n.stdout" > "$O/$n.stdout" ;;
  esac
}
for p in pairA burnsub burn; do run gx "$p" "$G1" w; done   # warm-up, discarded
for r in $(seq 1 "$ROUNDS"); do
  ENG=(gx cantrip-own cantrip-lto); [ "$r" -gt 0 ] && ENG=("${ENG[@]:$((r % 3))}" "${ENG[@]:0:$((r % 3))}")
  for p in pairA burnsub burn; do for e in "${ENG[@]}"; do [ "$p" = burn ] && [[ $e == cantrip* ]] && continue; for g in "$G1" "$G2"; do run "$e" "$p" "$g" "$r"; done; done; done
  for e in mk-fast mk-full; do for g in "$G1" "$G2"; do run "$e" burn "$g" "$r"; done; done
  quiet || { echo "wallclock.sh: load rose during round $r; its rows are void" >&2; touch "$O/VOID.r$r"; }
done
python3 -I - "$O" "$G1" "$G2" <<'PY'
import glob, re, statistics, sys
o, g1, g2 = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
def el(f):
    t = re.search(r"Elapsed \(wall clock\) time \(h:mm:ss or m:ss\): (?:(\d+):)?(\d+):([\d.]+)", open(f).read())
    return int(t[1] or 0) * 3600 + int(t[2]) * 60 + float(t[3])
rows = {}
for f in glob.glob(f"{o}/*.G{g2}.r*.time"):
    p, e, _, r = f.split("/")[-1][:-5].split(".")[:4]
    if r == "rw" or glob.glob(f"{o}/VOID.{r}"):
        continue
    a = f.replace(f".G{g2}.", f".G{g1}.")
    rows.setdefault((p, e), []).append(1e6 * (el(f) - el(a)) / (g2 - g1))
for (p, e), v in sorted(rows.items()):
    print(f"{p}\t{e}\tus_per_game_median={statistics.median(v):.1f}\tmin={min(v):.1f}\tmax={max(v):.1f}\trounds={len(v)}")
PY
