#!/usr/bin/env bash
# run-gated.sh CORE BINARY ARGS...: one pinned run with the counters open only around the timed rounds, by the fifo
# protocol of vizier's comparison harness. Prints the program's line, then the user-mode instructions and cycles.
# OP=raw_game counts cantrip in that harness; the default counts vizier there, and every program of this folder.
set -euo pipefail
core=$1 bin=$2; shift 2
d=$(mktemp -d); trap 'rm -r "$d"' EXIT; mkfifo "$d/control" "$d/ack"
VIZIER_PERF_DIR=$d VIZIER_PERF_OPERATION=${OP:-raw_game_search} taskset -c "$core" perf stat -x, --delay=-1 \
	--control="fifo:$d/control,$d/ack" -e instructions:u,cycles:u -o "$d/p.csv" -- "$bin" "$@" 2>/dev/null
grep ':u' "$d/p.csv" | cut -d, -f1,3
