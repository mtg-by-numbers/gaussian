#!/usr/bin/env bash
# shellcheck disable=SC2024,SC2054,SC2086  # redirects are meant for this shell; "-x," is perf's separator; $m is one word
# cg.sh: Callgrind instruction counts inside the engine frame only (xe_engine_step: every deal and answer, the drivers'
# canonical glue and policy excluded), G1=20 and G2=60 games, same start lines as measure.sh. Third-party runs as $XENG_USER.
set -uo pipefail
E=$(cd "$(dirname "$0")" && pwd); O=$E/logs; export GX_ORACLE_DIR=${GX_ORACLE_DIR:?set GX_ORACLE_DIR to the linked card-data release (tools/cards/fetch.sh)}
XENG_USER=${XENG_USER:-xeng}; XH=$(getent passwd "$XENG_USER" | cut -d: -f6); X=$XH/eb1219   # the sandboxed user, its home, its work dir
GX=${GX_BIN:-$E/gx-target/release/xengine}   # gaussian's xengine binary: a release build of the repository head
for p in pairA burnsub burn; do
  for G in 20 60; do
    head -n $G "$E/in/seeds.txt" > "$O/$p.seeds.$G"
    nice -n 10 valgrind --tool=callgrind '--toggle-collect=*xe_engine_step*' --callgrind-out-file="$O/$p.gx.G$G.cg" \
      "$GX" --seats 2 --decks "$E/in/$p" --games $G --seed-list "$O/$p.seeds.$G" --policy canon-random \
      > "$O/$p.gx.G$G.cg.stdout" 2> "$O/$p.gx.G$G.cg.stderr" &
    [ $p = burn ] && continue
    for e in cantrip-own cantrip-lto; do
      ( sudo -n -u "$XENG_USER" "$XH"/eb-run-in.sh $e cg "$p.$e.G$G.cg" -- --decks /tmp/in/$p --start /tmp/in/$p/start.jsonl --games $G --policy canon-random
        for s in cg cg.stdout cg.stderr; do sudo -n -u "$XENG_USER" cat "$X/out/$p.$e.G$G.cg.$s" > "$O/$p.$e.G$G.$s" 2>/dev/null; done
        mv "$O/$p.$e.G$G.cg.cg" "$O/$p.$e.G$G.cg" 2>/dev/null ) &
    done
  done
done
wait
echo cg-done
