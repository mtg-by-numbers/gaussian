#!/usr/bin/env bash
# cpu.sh [--seconds S] [--core C] [--hz HZ] [--binary PLAY] [--no-build] [--no-serve] [--port P]
#        [--pair m1|fdn-a|rg] [--policy commander|uniform]
#
# Where does a four-seat Commander game spend its CPU? Plays the four M1 decks with the commander bot on ONE pinned
# core (taskset) for S seconds (default 60) under `perf record` (frame-pointer call chains), then writes a pprof
# profile and serves pprof's flame graph:
#   OUT/perf.data       the raw recording          OUT/profile.pb.gz  pprof (go tool pprof OUT/profile.pb.gz)
#   OUT/folded.txt      folded stacks (any flame-graph tool)   OUT/top.txt  the top 40 by flat and cumulative time
# OUT is ~/.cache/gaussian/repro/cpu/<sha>-<utc>/. The last line is "cpu: <url>" (or the profile path with --no-serve).
# --pair fdn-a plays a two-seat Limited game ([game] seats = 2) of FDN pair A, the 40-card decks gorge's cross-engine
# bench plays against mtg-kernel, with stand-ins for cards that do not compile; --pair rg a 40-card RG mirror both
# engines play in full (crates/gx-bench/tests/fdn1v1). --policy uniform is the random player those benches use.
#
# The binary is the play example in the `profiling` profile (release codegen with line tables) plus frame pointers,
# built once per commit into ~/.cache/gaussian/repro/cpu/<sha>/play. Wall time, not instructions: for gated cost
# use cost.sh (Callgrind). A busy box only stretches the run; samples are on-CPU time of the pinned process.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=tools/lib/jobs.sh
. "$ROOT/tools/lib/jobs.sh"
secs=60 core="" hz=999 bin="" build=1 serve=1 port=0 pair=m1 policy=commander
while [ $# -gt 0 ]; do
  case $1 in
    --seconds) secs=$2; shift 2 ;; --core) core=$2; shift 2 ;; --hz) hz=$2; shift 2 ;;
    --binary) bin=$2; shift 2 ;; --no-build) build=0; shift ;; --no-serve) serve=0; shift ;;
    --port) port=$2; shift 2 ;; --pair) pair=$2; shift 2 ;; --policy) policy=$2; shift 2 ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "cpu: unknown argument $1" >&2; exit 2 ;;
  esac
done
case $secs$hz$port in *[!0-9]*) echo "cpu: --seconds, --hz and --port take numbers" >&2; exit 2 ;; esac
case $policy in commander|uniform) ;; *) echo "cpu: --policy is commander or uniform" >&2; exit 2 ;; esac
decks_dir=$ROOT/crates/gx-bench/tests/m1
case $pair in
  m1) decks='["001", "002", "004", "005"]' lists=ids standins=true seats=4 ;;
  fdn-a) decks='["FDN_top_04956_UG", "FDN_top_20626_WG", "FDN_top_04956_UG", "FDN_top_20626_WG"]'
    lists=names standins=true seats=2 decks_dir=$ROOT/crates/gx-bench/tests/fdn1v1 ;;
  rg) decks='["rg", "rg", "rg", "rg"]' lists=names standins=false seats=2 decks_dir=$ROOT/crates/gx-bench/tests/fdn1v1 ;;
  *) echo "cpu: --pair is m1, fdn-a or rg" >&2; exit 2 ;;
esac
[ "$secs" -le 540 ] || { echo "cpu: at most 540 s (no job over 10 minutes)" >&2; exit 2; }
command -v perf >/dev/null || { echo "cpu: perf is not installed" >&2; exit 3; }
[ "$(cat /proc/sys/kernel/perf_event_paranoid)" -le 2 ] || { echo "cpu: kernel.perf_event_paranoid > 2: perf cannot sample this user's processes" >&2; exit 3; }
[ -e "$ROOT/.cards/oracle-grammar" ] || bash "$ROOT/tools/cards/fetch.sh" >/dev/null
# Default core: the last one, which the scheduler fills last.
[ -n "$core" ] || core=$(( $(nproc) - 1 ))

sha=$(git -C "$ROOT" rev-parse --short=10 HEAD)
base=$HOME/.cache/gaussian/repro/cpu
if [ -z "$bin" ]; then
  bin=$base/$sha/play
  if [ ! -x "$bin" ]; then
    [ "$build" = 1 ] || { echo "cpu: no profiling build for $sha (drop --no-build)" >&2; exit 3; }
    echo "cpu: building play (profiling profile, frame pointers) for $sha" >&2
    tgt=$ROOT/target/cpu-prof
    PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$tgt RUSTFLAGS="-C force-frame-pointers=yes" \
      CARGO_BUILD_JOBS=$(gx_jobs) nice -n 19 cargo build -q --profile profiling -p gx-bench --example play
    mkdir -p "$base/$sha" && cp "$tgt/profiling/examples/play" "$bin"
  fi
fi

out=$base/$sha-$(date -u +%Y%m%dT%H%M%SZ); mkdir -p "$out"
# Far more seeds than S seconds can play: the run is cut by time, not by its seed range. One worker on one core.
cat >"$out/run.toml" <<TOML
[run]
name = "cpu-profile-$pair"
decks = $decks
lists = "$lists"
standins = $standins
orders = "cyclic"
seeds = [1, 1000000]
cap = 20000
out = "$out/games.jsonl"

[game]
seats = $seats

[[seat]]
policy = "$policy"
TOML

echo "cpu: $pair ($seats seats, $policy), core $core, $secs s at $hz Hz, $bin" >&2
cd "$ROOT"
GX_DECKS_DIR=${GX_DECKS_DIR:-$decks_dir} taskset -c "$core" "$bin" "$out/run.toml" --workers 1 >"$out/play.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
# Past card loading and linking: profile the games, not start-up. The first game row marks the start.
for _ in $(seq 1 120); do [ -s "$out/games.jsonl" ] && break; kill -0 "$pid" 2>/dev/null || break; sleep 1; done
kill -0 "$pid" 2>/dev/null || { echo "cpu: play exited early:" >&2; tail -5 "$out/play.log" >&2; exit 1; }
perf record -q --all-user -F "$hz" --call-graph fp -p "$pid" -o "$out/perf.data" -- sleep "$secs" 2>"$out/perf.log" || true
kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; trap - EXIT
games=$(cat "$out/games.jsonl" 2>/dev/null | wc -l)

perf script -F tid,ip,sym,dso -i "$out/perf.data" 2>/dev/null >"$out/stacks.txt"
python3 "$ROOT/tools/repro/perf2pprof.py" "$out/stacks.txt" "$out/profile.pb.gz" --hz "$hz" --folded "$out/folded.txt" >&2
rm -f "$out/stacks.txt"
GO=$(command -v go || echo /usr/local/go/bin/go)
"$GO" tool pprof -top -nodecount=40 "$out/profile.pb.gz" >"$out/top.txt" 2>/dev/null || true
"$GO" tool pprof -top -cum -nodecount=40 "$out/profile.pb.gz" >>"$out/top.txt" 2>/dev/null || true
turns=$(python3 -I -c 'import json,sys; print(sum(json.loads(l)["turns"] for l in open(sys.argv[1])))' "$out/games.jsonl" 2>/dev/null || echo 0)
echo "cpu: $games games, $turns turns played in $secs s on core $core ($pair); $out" >&2
sed -n '1,25p' "$out/top.txt" >&2
if [ "$serve" = 1 ]; then
  [ "$port" != 0 ] || port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
  echo "cpu: http://127.0.0.1:$port/ui/flamegraph  (pprof; Ctrl-C stops it)"
  exec "$GO" tool pprof -no_browser -http="127.0.0.1:$port" "$out/profile.pb.gz"
fi
echo "cpu: $out/profile.pb.gz"
