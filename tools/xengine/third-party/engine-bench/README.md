# Engine comparison scripts (cantrip, mtg-kernel)

The measuring scripts behind the speed page's "How does gaussian compare with cantrip and mtg-kernel?"
section (`docs/bench/README.md`, 2026-12-19). Nothing from either engine is copied here. `driver/gx_uniform_games.rs`
is our own program that calls mtg-kernel's public session API; the cantrip driver is the repository's
`tools/xengine/third-party/xengine.rs` (staged into a clone by `driver/tp-build-in.sh`). Third-party engines are
cloned, built and run only as the sandboxed user `$XENG_USER` (default `xeng`), offline, inside bwrap: no network,
`/home` hidden. Never run them as yourself.

| File | Does |
|---|---|
| `measure.sh` | instructions (`perf stat -e instructions:u`) and peak memory for every pair; load-independent |
| `cg.sh` | Callgrind, `xe_engine_step` frame only (the engine, without the adapter and the policy) |
| `wallclock.sh` | wall time per game on a pinned core; refuses above 0.1 load per core |
| `summarize.py` | per-game instructions, peak RSS, turns and decisions from `logs/` |
| `driver/eb-run-in.sh` | runs one engine as `$XENG_USER` in bwrap with one measure (`perf`, `time`, `cg`, `cgall`, `plain`) |
| `driver/tp-build-in.sh`, `driver/mk-build-in.sh` | build the cantrip example (own profile, fat LTO) and the mtg-kernel example, offline |
| `driver/gx_uniform_games.rs` | mtg-kernel's two-seat games, a seeded uniform draw over its legal actions; `--lane fast\|full` |
| `in/seeds.txt` | the 300 seeds |

## What is not here

- **Pair 1's two decks** (mono white, mono blue; the 12-02 wall-clock report's pair 1). Decklists name cards, so
  they stay out of the repository, as for `../headtohead.sh`. Put them in `in/pairA/` as `deck-06.txt` and
  `deck-07.txt`, one `N name` line per card.
- **The Burn lists** (`in/burn/`, `in/burnsub/`, `in/mkall/`, and the mtg-kernel catalog decks). They are mtg-kernel's
  own catalog data. Copy `Burn.txt` out of its catalog as `$XENG_USER` into `in/burn/Burn-a.txt` and `Burn-b.txt`;
  `in/burnsub/Burnsub-a.txt` and `-b` are the same list with one card (cantrip lacks it) replaced by 4 lands.
  `measure.sh` stops with a message while `in/burn` or `in/burnsub` is missing (`PAIRS="pairA"` skips them).
- The two clones and their toolchain: a cantrip clone (`CANTRIP_SRC`, default `~/tp` of `$XENG_USER`) and an
  mtg-kernel clone (`~/mk`), each with vendored crates (`--offline`), and `~/rust` (a toolchain).

## Setup

All as `$XENG_USER`, repository head `H` = gaussian `6858d2f0a2`, cantrip `9163f83f1a`, mtg-kernel `30572d5f13`.

```sh
export XENG_USER=xeng CANTRIP_COMMIT=9163f83f1a876a4433f3abcc92e754881ffaf47a
cd tools/xengine/third-party/engine-bench
XH=$(getent passwd "$XENG_USER" | cut -d: -f6)
# 1. gaussian: release build of xengine, then point GX_BIN at it (default: ./gx-target/release/xengine)
CARGO_BUILD_JOBS=4 nice -n 15 cargo build --release -p gx-oracle --bin xengine   # as the repository's runbook says
export GX_ORACLE_DIR=/path/to/linked/card-data   # tools/cards/fetch.sh
# 2. cantrip: stage gaussian's driver and canonical policy into its clone, build both profiles
tar -c -C ../../../.. --transform 's,^tools/xengine/third-party/,tp/,;s,^crates/gx-oracle/src/,oracle/,' \
  tools/xengine/third-party/{xengine,canon_glue,canon_choose,xe_ops,canon_map,xe_files}.rs \
  crates/gx-oracle/src/{canon.rs,trace.rs,canon,trace} \
  | sudo -n -u "$XENG_USER" env CANTRIP_COMMIT=$CANTRIP_COMMIT bash -s stage < driver/tp-build-in.sh
for m in build-own build-lto; do sudo -n -u "$XENG_USER" env CANTRIP_COMMIT=$CANTRIP_COMMIT bash -s $m < driver/tp-build-in.sh; done
# 3. mtg-kernel: stage the driver into its clone (mtg-kernel/examples/), build it
sudo -n -u "$XENG_USER" tee "$XH/mk/mtg-kernel/examples/gx_uniform_games.rs" < driver/gx_uniform_games.rs >/dev/null
sudo -n -u "$XENG_USER" bash -s < driver/mk-build-in.sh
# 4. the runner, in the sandboxed user's home
sudo -n -u "$XENG_USER" tee "$XH/eb-run-in.sh" < driver/eb-run-in.sh >/dev/null && sudo -n -u "$XENG_USER" chmod +x "$XH/eb-run-in.sh"
```

`tp-build-in.sh` takes its mode (`stage`, `build-own`, `build-lto`) as its first argument; with `bash -s MODE`, as above.

## The numbers, one command each

Run from this directory; outputs go to `logs/` (`wall/` for wall time). `export CANTRIP_COMMIT=9163f83f1a` first, so the
trace header names the engine commit. Gentle: the scripts `nice` every run and are single-threaded.

| Number on the page | Command | Reads |
|---|---|---|
| Per game, whole process, every engine, every pair (pair 1 `pairA`, Burn with a card swapped `burnsub`, Burn `burn`; mtg-kernel's own Burn mirror, fast and full session) | `./measure.sh` then `python3 -I summarize.py` | `(I(300) - I(100)) / 200`, two repeats, `logs/*.perf`; the warm-up run is discarded |
| cantrip fat LTO (192M / 511M) | the same run: rows `*.cantrip-lto.*` | |
| Matched games ("300 of 300") | `measure.sh` writes the trace of both engines | `cmp logs/pairA.gx.trace logs/pairA.tp.trace`, and `games_check` in the summary |
| In the engine, per game (13.8M against 203M, 9.8M / 54M) | `./cg.sh` | each `logs/<pair>.<engine>.G60.cg` and `.G20.cg`: `(summary: G60 - summary: G20) / 40`, `grep -m1 '^summary:' FILE` |
| Peak memory (93 MB, 103 MB, 13 MB) | the same `measure.sh` run | `peak_rss_MB` in the summary, from `logs/*.G300.mem.time` |
| Wall microseconds per game (the 12-02 row is stale; none taken on 12-19) | `./wallclock.sh` (after `measure.sh`; quiet box only) | median over `ROUNDS=6` rounds, printed at the end |

Settings, all environment variables: `G1=100 G2=300 REPS=2` (`measure.sh`), `PAIRS`, `MKLANES` (default `fast full`),
`CORE=8 ROUNDS=6` (`wallclock.sh`), `GX_BIN`, `GX_ORACLE_DIR` (required), `XENG_USER`, `CANTRIP_COMMIT`.
Both counts use two seats, one core, the canonical random policy (`--policy canon-random`) and the same start lines on
both engines (gaussian deals them with `--start-out`; cantrip plays them with `--start`). mtg-kernel cannot play the
mono-colour decks, so it plays its own Burn mirror with a uniform draw.
