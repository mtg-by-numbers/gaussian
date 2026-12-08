#!/usr/bin/env bash
# headtohead.sh: the third-party engine head-to-head run (#3441), quarantine box only, as its throwaway user.
#
#   headtohead.sh BIN DECKS SEEDS OUT
#
# BIN holds gx-xengine (gaussian's driver), tp-xengine and tpl-xengine (the third-party driver built with
# that project's release profile, and with fat LTO and one codegen unit), tp-bench (its own bench, unmodified)
# and parity/ (this tree's tools/xengine/parity). DECKS holds candidate *.txt lists: the first two that both
# drivers' --check accept are played. SEEDS holds one seed a line. OUT gets numbers and hashes only
# (rows.tsv, verdict.txt, matched.*.json, run.jsonl); traces and Valgrind outputs stay in OUT.work.
#
# Smoke (B5): gaussian deals and writes start.jsonl and its traces; the third-party driver plays the same
# start lines; tools/xengine/parity/matched.py takes the matched set S (two-level rule, B4). With fewer than
# XE_MIN matched games it stops after the divergence census: no speed row. Measurement (B6): the determinism
# checks (any failure voids that engine's rows), wall rounds on one pinned core in rotated order, Callgrind
# (whole process and `xe_engine_step` only) and DHAT on S and 3S, the copy, fork and undo ops, and the
# third-party bench as it ships.
#
# Env: GX_REV, TP_REV (trace headers), GX_ORACLE_DIR (gaussian's card data), XE_CORE (8), XE_ROUNDS (6),
# XE_GAMES (200), XE_MIN (20), XE_OPS_GAMES (10), XE_OPS_REPS (1000). Never writes under /tmp.
set -euo pipefail

BIN=$(readlink -f "${1:?BIN}")
DECKS=$(readlink -f "${2:?DECKS}")
SEEDS=$(readlink -f "${3:?SEEDS}")
OUT=$(readlink -m "${4:?OUT}")
W="$OUT.work"
CORE=${XE_CORE:-8}
NCPU=$(nproc) # the eight-process check pins CORE..CORE+7, wrapped onto the cores there are
ROUNDS=${XE_ROUNDS:-6}
GAMES=${XE_GAMES:-200}
MIN=${XE_MIN:-20}
OPS_GAMES=${XE_OPS_GAMES:-10}
OPS_REPS=${XE_OPS_REPS:-1000}
PAR="$BIN/parity"
mkdir -p "$OUT" "$W/decks" "$W/vg"
export TMPDIR="$W"

log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" | tee -a "$OUT/log.txt" >&2; }
row() { printf '%s\t%s\t%s\n' "$1" "$2" "$3" >>"$OUT/rows.tsv"; }
verdict() {
	printf '%s\n' "$*" >"$OUT/verdict.txt"
	log "verdict: $*"
}
matched() { python3 -I "$PAR/matched.py" "$@"; }
jget() { # jget FILE PATH: a JSON document (or a run's last stdout line), indexed by PATH such as '["a"]["b"]'
	python3 -I - "$1" "$2" <<'PY'
import json, sys
t = open(sys.argv[1]).read()
try:
    d = json.loads(t)
except ValueError:
    d = json.loads(t.strip().splitlines()[-1])
for k in json.loads("[" + sys.argv[2].replace("][", ",").strip("[]") + "]"):
    d = d[k]
print(d)
PY
}

# The three drivers by name; every measured run plays start lines (`--only`), never fresh deals.
declare -A EXE=([gx]="$BIN/gx-xengine" [tp]="$BIN/tp-xengine" [tpl]="$BIN/tpl-xengine")
ENGINES=(gx tp tpl)
PRE=()
run() { # run ENGINE POLICY [args...]: one driver run, stdout JSON last line; PRE prefixes the command
	local e=$1 pol=$2
	shift 2
	if [[ "$e" == gx ]]; then
		"${PRE[@]}" "${EXE[gx]}" --seats 2 --decks "$W/decks" --games "$GAMES" --seed-list "$SEEDS" --policy "canon-$pol" "$@"
	else
		XENGINE_START_SHA256="$SHA" XENGINE_ENGINE_COMMIT="${TP_REV:-unknown}" \
			"${PRE[@]}" "${EXE[$e]}" --decks "$W/decks" --start "$W/start.jsonl" --policy "canon-$pol" "$@"
	fi
}
pinned() { # pinned CPU ENGINE POLICY [args...]: run on that core alone
	local PRE=(taskset -c "$1")
	shift
	run "$@"
}
timed() { # timed FILE ENGINE POLICY [args...]: pinned on CORE under time -v, its report into FILE
	local PRE=(taskset -c "$CORE" /usr/bin/time -v -o "$1")
	shift
	run "$@"
}
quiet() { # waits (10 min at most) for load per core under 0.1
	local i
	for i in $(seq 60); do
		if python3 -I -c 'import os,sys; sys.exit(0 if os.getloadavg()[0] / os.cpu_count() < 0.1 else 1)'; then
			return 0
		fi
		[[ "$i" == 60 ]] || sleep 10
	done
	log "load per core stayed over 0.1"
	return 1
}

# ---- B5 smoke: the decks, the start file, both engines' traces, the matched set
log "start: gaussian ${GX_REV:-?} third-party ${TP_REV:-?} on $(nproc) cpus"
{ valgrind --version; python3 --version; } >"$OUT/tools.txt" 2>&1
"${EXE[gx]}" --check --decks "$DECKS" >"$W/check.gx.tsv"
"${EXE[tp]}" --check --seats 2 --decks "$DECKS" >"$W/check.tp.tsv"
picked=0
for f in "$DECKS"/*.txt; do
	stem=$(basename "$f" .txt)
	if ! cut -f1 "$W/check.gx.tsv" "$W/check.tp.tsv" | grep -qx -- "$stem"; then
		cp "$f" "$W/decks/"
		row decks "$stem" picked
		picked=$((picked + 1))
		[[ "$picked" -lt 2 ]] || break
	fi
done
[[ "$picked" == 2 ]] || {
	verdict "stop: fewer than two decks both engines accept"
	exit 3
}
for pol in fixed random; do
	run gx "$pol" --start-out "$W/start.$pol.jsonl" --trace "$W/gx.$pol.trace" >"$W/gx.$pol.json"
done
cmp -s "$W/start.fixed.jsonl" "$W/start.random.jsonl" || {
	verdict "stop: gaussian's start file depends on the policy"
	exit 3
}
cp "$W/start.fixed.jsonl" "$W/start.jsonl"
SHA=$(sha256sum "$W/start.jsonl" | cut -d' ' -f1)
row run start_sha256 "$SHA"
for pol in fixed random; do
	if ! run tp "$pol" --trace "$W/tp.$pol.trace" >"$W/tp.$pol.json" 2>"$W/tp.$pol.err"; then
		tail -c 2000 "$W/tp.$pol.err" | sed 's/\t/ /g' >"$OUT/tp.$pol.err.txt"
		verdict "stop: the third-party driver failed the smoke on canon-$pol (tp.$pol.err.txt)"
		exit 3
	fi
	matched match --trace "gaussian=$W/gx.$pol.trace" --trace "third-party=$W/tp.$pol.trace" \
		--out "$OUT/matched.$pol.json" --only-out "$W/S.$pol.txt" --min "$MIN" | tee -a "$OUT/log.txt"
done
N=$(jget "$OUT/matched.fixed.json" '["matched_count"]')
row run matched_fixed "$N/$GAMES"
row run matched_random "$(jget "$OUT/matched.random.json" '["matched_count"]')/$GAMES"
if [[ "$N" -lt "$MIN" ]]; then
	verdict "census only: $N of $GAMES canon-fixed games matched, under $MIN (no speed row)"
	exit 0
fi

# ---- B6 measurement over S (canon-fixed)
S="$W/S.fixed.txt"
cat "$S" "$S" "$S" >"$W/S3.txt"
head -n "$OPS_GAMES" "$S" >"$W/Sops.txt"
C=$(jget "$OUT/matched.fixed.json" '["canonical_decisions"]')
row run canonical_decisions_S "$C"
declare -A VOID=()
expect() { # expect ENGINE KEY: the hash a run of S (KEY S) or 3S must print, from that engine's parity trace
	local who=gaussian
	[[ "$1" == gx ]] || who=third-party
	jget "$OUT/matched.fixed.json" "[\"hash\"][\"$who\"][\"$2\"]"
}
check() { # check ENGINE KEY RUNJSON WHAT
	if ! matched check "$3" --expect "$(expect "$1" "$2")" >>"$OUT/log.txt" 2>&1; then
		VOID[$1]=1
		row "$1" "determinism_fail" "$4"
	fi
}
# Determinism: two full runs byte-identical (and the LTO build's trace equal to the default build's), S and 3S
# reproduce the parity hash, pinned against unpinned, one process against eight, the ops runs' games unchanged.
run gx fixed --trace "$W/gx.fixed.2.trace" >/dev/null
cmp -s "$W/gx.fixed.trace" "$W/gx.fixed.2.trace" || { VOID[gx]=1; row gx determinism_fail trace-twice; }
run tp fixed --trace "$W/tp.fixed.2.trace" >/dev/null
cmp -s "$W/tp.fixed.trace" "$W/tp.fixed.2.trace" || { VOID[tp]=1; row tp determinism_fail trace-twice; }
run tpl fixed --trace "$W/tpl.fixed.trace" >/dev/null
cmp -s "$W/tp.fixed.trace" "$W/tpl.fixed.trace" || { VOID[tpl]=1; row tpl determinism_fail trace-vs-default-build; }
for e in "${ENGINES[@]}"; do
	pinned "$CORE" "$e" fixed --only "$S" >"$W/$e.S.json"
	check "$e" S "$W/$e.S.json" pinned-S
	pinned "$CORE" "$e" fixed --only "$W/S3.txt" >"$W/$e.S3.json"
	check "$e" 3S "$W/$e.S3.json" pinned-3S
	run "$e" fixed --only "$S" >"$W/$e.S.free.json"
	check "$e" S "$W/$e.S.free.json" unpinned
	for i in $(seq 0 7); do
		pinned $(((CORE + i) % NCPU)) "$e" fixed --only "$S" >"$W/$e.S.p$i.json" &
	done
	wait
	for i in $(seq 0 7); do check "$e" S "$W/$e.S.p$i.json" "eight-processes-$i"; done
	run "$e" fixed --only "$W/Sops.txt" --ops 25,50,75 --ops-reps "$OPS_REPS" >"$W/$e.ops.json"
	own=tp
	[[ "$e" != gx ]] || own=gx
	if ! matched check "$W/$e.ops.json" --expect "$(matched hash "$W/$own.fixed.trace" --only "$W/Sops.txt")" >>"$OUT/log.txt" 2>&1; then
		VOID[$e]=1
		row "$e" determinism_fail ops-changed-the-game
	fi
	tail -n 1 "$W/$e.ops.json" | sed "s/^/$e\t/" >>"$OUT/run.jsonl"
done
row all determinism_not_run fork-played-to-the-end

# Time: ROUNDS rounds on one pinned core, engines in rotated order, the box quiet: the play loop's CPU seconds
# (`cpu_s`, both drivers read /proc/self/schedstat) and, with /usr/bin/time, the whole process's elapsed and RSS.
quiet || row run quiet_fail "load over 0.1 per core at the wall rounds"
for r in $(seq 0 $((ROUNDS - 1))); do
	for j in 0 1 2; do
		e=${ENGINES[$(((r + j) % 3))]}
		if [[ -x /usr/bin/time ]]; then
			timed "$W/$e.time.$r" "$e" fixed --only "$S" >"$W/$e.wall.$r.json"
			grep -E 'Maximum resident|Elapsed' "$W/$e.time.$r" | sed "s/^\t*/$e\tround$r\t/" >>"$OUT/time.tsv"
		else
			pinned "$CORE" "$e" fixed --only "$S" >"$W/$e.wall.$r.json"
		fi
		check "$e" S "$W/$e.wall.$r.json" "wall-round-$r"
		row "$e" "cpu_secs_S_round$r" "$(jget "$W/$e.wall.$r.json" '["cpu_s"]')"
	done
done

# Callgrind and DHAT, S and 3S (start-up cancels in 3S minus S), in parallel: the counts do not depend on load.
vg() { # vg ENGINE NAME VALGRIND-ARGS -- RUN-ARGS
	local e=$1 name=$2
	shift 2
	local args=()
	while [[ "$1" != -- ]]; do
		args+=("$1")
		shift
	done
	shift
	if [[ "$e" == gx ]]; then
		valgrind "${args[@]}" "${EXE[gx]}" --seats 2 --decks "$W/decks" --games "$GAMES" --seed-list "$SEEDS" \
			--policy canon-fixed "$@" >"$W/vg/$e.$name.stdout" 2>"$W/vg/$e.$name.err"
	else
		XENGINE_START_SHA256="$SHA" valgrind "${args[@]}" "${EXE[$e]}" --decks "$W/decks" --start "$W/start.jsonl" \
			--policy canon-fixed "$@" >"$W/vg/$e.$name.stdout" 2>"$W/vg/$e.$name.err"
	fi
}
for e in "${ENGINES[@]}"; do
	for set in S S3; do
		list="$W/$set.txt"
		[[ "$set" == S ]] && list="$S"
		vg "$e" "cg.$set" --tool=callgrind "--callgrind-out-file=$W/vg/$e.cg.$set.out" -- --only "$list" &
		vg "$e" "cgr.$set" --tool=callgrind "--callgrind-out-file=$W/vg/$e.cgr.$set.out" -- --only "$list" &
		vg "$e" "ce.$set" --tool=callgrind "--callgrind-out-file=$W/vg/$e.ce.$set.out" '--toggle-collect=*xe_engine_step*' -- --only "$list" &
		vg "$e" "dh.$set" --tool=dhat --num-callers=500 "--dhat-out-file=$W/vg/$e.dh.$set.json" -- --only "$list" &
	done
	for op in copy fork undo; do
		vg "$e" "op.$op" --tool=callgrind "--callgrind-out-file=$W/vg/$e.op.$op.out" "--toggle-collect=*xe_op_$op*" -- \
			--only "$W/Sops.txt" --ops 25,50,75 --ops-reps "$OPS_REPS" &
	done
	vg "$e" "dh.ops" --tool=dhat --num-callers=500 "--dhat-out-file=$W/vg/$e.dh.ops.json" -- \
		--only "$W/Sops.txt" --ops 25,50,75 --ops-reps "$OPS_REPS" &
done
wait
for e in "${ENGINES[@]}"; do
	check "$e" S "$W/vg/$e.cg.S.stdout" callgrind-S
	check "$e" 3S "$W/vg/$e.cg.S3.stdout" callgrind-3S
	check "$e" S "$W/vg/$e.ce.S.stdout" callgrind-engine-S
	check "$e" S "$W/vg/$e.dh.S.stdout" dhat-S
	for k in cg cgr ce; do
		for set in S S3; do row "$e" "ir_${k}_$set" "$(matched ir "$W/vg/$e.$k.$set.out" || echo NA)"; done
	done
	for set in S S3 ops; do
		row "$e" "dhat_$set" "$(matched dhat "$W/vg/$e.dh.$set.json" --frame xe_engine_step || echo NA)"
	done
	for op in copy fork undo; do
		row "$e" "ir_op_$op" "$(matched ir "$W/vg/$e.op.$op.out" || echo NA)"
		row "$e" "dhat_op_$op" "$(matched dhat "$W/vg/$e.dh.ops.json" --frame "xe_op_$op" || echo NA)"
	done
	[[ -z "${VOID[$e]:-}" ]] || row "$e" void "determinism failed: its rows do not count"
done

# Its own bench, unmodified: its own games and random seat, not comparable.
taskset -c "$CORE" "$BIN/tp-bench" --games 256 --forks >"$W/tp-bench.txt" 2>&1 || row tp bench_failed "$?"
tail -n 40 "$W/tp-bench.txt" >"$OUT/tp-bench.txt"

python3 -I - "$OUT" "$N" "$C" "$OPS_REPS" "$OPS_GAMES" <<'PY'
import json, statistics, sys
out, n, c, reps, ops_games = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
rows = {}
for line in open(f"{out}/rows.tsv"):
    e, k, v = line.rstrip("\n").split("\t", 2)
    try:
        v = json.loads(v)  # a count, a DHAT split; anything else stays text and counts as missing
    except ValueError:
        pass
    rows.setdefault(e, {})[k] = v
def num(r, k):
    return r.get(k) if isinstance(r.get(k), (int, float)) else None
def split(r, k):
    return r.get(k) if isinstance(r.get(k), dict) else None
summary = {"matched": n, "canonical_decisions": c}
for e in ("gx", "tp", "tpl"):
    r, s = rows.get(e, {}), {}
    walls = [v for k, v in r.items() if k.startswith("cpu_secs_S_round") and isinstance(v, (int, float))]
    # schedstat advances by scheduler ticks (about 1 ms): a total under 1 s is not read to 0.1%.
    if walls and min(walls) >= 1.0:
        s["cpu_us_per_game"] = [round(1e6 * x / n, 2) for x in (statistics.median(walls), min(walls), max(walls))]
    elif walls:
        s["cpu_us_per_game"] = "too short to time: under 1 s of CPU per round"
    for k in ("cg", "ce"):
        a, b = num(r, f"ir_{k}_S"), num(r, f"ir_{k}_S3")
        if a is not None and b is not None:
            s[f"ir_{k}_per_game"] = round((b - a) / (2 * n), 1)
            s[f"ir_{k}_per_decision"] = round((b - a) / (2 * c), 1)
    a, b = num(r, "ir_cg_S"), num(r, "ir_cgr_S")
    if a is not None and b is not None:
        s["ir_repeat_rel"] = round(abs(a - b) / max(a, 1), 6)
    a, b = split(r, "dhat_S"), split(r, "dhat_S3")
    if a and b:
        for part in ("total", "frame"):
            s[f"alloc_{part}_per_game"] = {q: round((b[part][q] - a[part][q]) / (2 * n), 1) for q in ("blocks", "bytes")}
    stops = reps * 3 * min(n, ops_games)
    for op in ("copy", "fork", "undo"):
        if num(r, f"ir_op_{op}") is not None:
            s[f"op_{op}_ir"] = round(r[f"ir_op_{op}"] / stops, 1)
        if split(r, f"dhat_op_{op}"):
            s[f"op_{op}_bytes"] = round(r[f"dhat_op_{op}"]["frame"]["bytes"] / stops, 1)
    s["void"] = "void" in r
    summary[e] = s
for line in open(f"{out}/run.jsonl"):
    e, doc = line.split("\t", 1)
    for op, v in json.loads(doc).get("ops", {}).items():
        ok = v["cpu_ns"] >= 100_000_000  # at least 100 ticks
        summary[e][f"op_{op}_cpu_ns"] = round(v["cpu_ns"] / max(v["n"], 1), 1) if ok else "too short to time"
json.dump(summary, open(f"{out}/summary.json", "w"), indent=1, sort_keys=True)
PY
verdict "measured: $N of $GAMES canon-fixed games matched (summary.json)"
