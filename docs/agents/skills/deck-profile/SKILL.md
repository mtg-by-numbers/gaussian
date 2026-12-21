---
name: deck-profile
description: Profile real precon decks in four-seat Commander games - pick every deck at least 95% supported, play batches with the heuristic bot (or the search bot at seat 0), count how often derived views go stale, refresh and rebuild and why, find decks whose turns cost more than the field (mirror tables first, an opponent fit, robust z), profile the worst with perf and callgrind, and file or comment on perf issues. Use for "which decks are slow", "how often is our bookkeeping dirty", "missed delta updates", a rerun on a new commit, or before choosing the next Commander speed pass.
---

# Deck profile

[commander-perf-pass](../commander-perf-pass/SKILL.md) ranks instruction counts on the fixed `cmdr_*` tables. This page plays the **real precons** with bot seats, counts the bookkeeping of the derived views, and asks which deck costs more than the others and why. It finds the causes; a pass removes one.

![The deck profile: pick decks at least 95% supported, play batches with a counting build, analyse per deck (mirrors first, opponent fit, robust z), profile the outlier with the plain build, then file or comment. Harness cost and pod effect are never a finding.](../../img/skill-deck-profile.svg)

<!-- main-table -->
| Step | Done when | Time |
|---|---|---|
| 1. Set up | worktree at `origin/main`, card data linked, decks picked | 2 min |
| 2. Count build | release `play` with the counters, and a plain twin | 6 min (fat LTO, warm cache) |
| 3. Smoke | 2 pods of 3 seeds run, row hashes equal the plain build's | 1 min |
| 4. Batches | mirrors, then mixed pods, then the search seat | hbot 16,000 to 40,000 games in 1 to 4 min; search at 32 sims 2,400 games in 6 min; 9,600 at 100 sims in 25 min |
| 5. Analyse | per-deck table, flags with their driving factor, views table | 5 to 15 s a batch |
| 6. Profile | the dearest and cheapest mirror under callgrind, one perf record | perf 30 s plus 1 to 2 min; callgrind 12 games 3 min |
| 7. File | each finding is an issue or a comment on one | 5 to 10 min each |

Run in 5 to 30 minute increments, read the analysis after each, and let it choose the next batch. Stop when two batches in a row add no new finding; 351,620 games over 15 batches was enough on the first run.

## 1. Set up

```sh
git fetch -q origin main
git worktree add .worktrees/deckprof-MMDD origin/main --detach
cd .worktrees/deckprof-MMDD
export GX_ORACLE_DIR=<the cached release crates/gx-front/src/ogram.rs pins>
ln -sfn "$GX_ORACLE_DIR" .cards/oracle-grammar
export GX_DECKS_DIR=<the cached precon lists>
D=<scratch dir outside the worktree, on disk>; mkdir -p "$D"/{bin,batches}
```

Reuse a cached release; never `tools/cards/fetch.sh` onto a busy box and never touch the main checkout. Make a second detached worktree at the same commit with no patch: it builds the **plain** binary that confirms every repro and is the one you profile. `/tmp` is RAM; keep every output in `$D`.

**The 95% rule.** Read the newest cover table (`python3 tools/cover/cover.py refresh --tree $PWD`, then its `cards.tsv`: column `status`, `compiled` is supported) and each deck's list (count, oracle id, section). A deck qualifies when at least 95% of its card **copies** are compiled; count copies, so basics weigh by number. First run: 12 of 117 precons qualified (001 002 003 004 005 087 093 094 095 096 098 117). Report the deck set with the cover table's id. The driver's `standins = true` replaces each unsupported card by a supported card of the same primary type, inside the commander's identity, nearest mana value; the summary line stamps the stand-ins per deck.

## 2. The counting build

The counters are a local measurement patch, **never merged**: a patch to the hot path would show up in the bench rows. Until a flag-gated version exists (see the issue the first run drafted), apply the hooks below by hand, behind one cargo feature (`gx-state/deckprof`), so that without the feature each hook compiles to nothing (`prof::ON == false`).

```sh
CARGO_TARGET_DIR=$D/target CARGO_BUILD_JOBS=4 nice -n 15 \
  cargo build --release -p gx-bench --bin play --features gx-state/deckprof
cp $D/target/release/play $D/bin/play-vN        # freeze a copy per batch series
# in the plain worktree, no patch, no feature:
cargo build --release -p gx-bench --bin play && cp target/release/play $D/bin/play-plain
```

**What the counters mean and where they hook.** All live in one `prof` module of `gx-state`, are process-global atomics, and go to one of 8 buckets, seat by phase (0 the bot choosing on its own copy, 1 the engine stepping the answer; a search seat's whole answer is phase 1). Run one game at a time per process (`--workers 1`) and the counts are exact.

<details>
<summary>Full numbers: the counters, their hooks and meanings, 10 rows</summary>

| Counter | Hook | Meaning |
|---|---|---|
| events by kind, and fresh to stale transitions of each view by the event kind that caused them | `emit`, before the stale bump | which events dirty which views; the table "event kinds that stale views" |
| coarse bumps, and which fresh bits each cleared | `DerivedRegions::bump_from`, called by mark rollback and guard rollback | a bump that clears the whole fresh mask; "over-clear" counts bits the exact stale set would have kept (about 0 on the first run, so narrowing the mask gains nothing) |
| dependents unfreshed by a redeal | the chars `adopt` path | how many views a hidden-information redeal dirties |
| owed rebuilds | `owe_rebuild` | a refresh failed, so the next pull rebuilds in full. **0 on the first run**: this is the "needs rebuilding" signal |
| pulls: requested, served by the fresh mask, dynamic path, served by a kept answer | `derive` `pull`, dynamic `pull` | how often a view is asked for and how often it is already fresh |
| refreshes: total, full because generation 0 or a rebuild owed, skipped (mask clear but stamps equal), entries re-tested, ns, output moved, failed | `refresh_closure`, dynamic `refresh` | the cost of bookkeeping; "full" at generation 0 is once per view per game and is not a defect |
| dynamic condition checks: always, dirty, clean | dynamic `refresh` | how often a dynamic effect had to be re-evaluated |
| refreshes, their ns, and the ones that moved nothing, by view and **first staler** | `refresh_done` | the first staler since that view's last refresh: an event kind, or mark rollback, guard rollback, chars adopt, a dependency's output moved, unknown. No-move is meaningful for `chars` only |
| search-side coarse bumps by site | `bump_site` from the search seat root and the redeal | the root one never clears a fresh bit; the redeal one does |
| rollbacks run, by call site | marks, guard, and each `rollback::to_mark` call in `gx-core` | which probe is rolled back; keep a table of site names |

</details>

The driver side writes, with `GX_DECKPROF_OUT=FILE`, one JSON line per game (per seat: deck, decisions, ns total, bot, engine and max, ns and turns while active, the refresh counters of both phases, per-turn ns, the five slowest decisions) and at exit `FILE.agg.json`, all counters summed per deck and phase. `GX_DECKPROF_TRACE=SEED` (the seed is the game number) prints every decision of that game to stderr: this is how a loop is read.

Check the patch is inert: play six games with and without it; the row hashes must be equal.

## 3. Run files and batches

The driver is the `play` example of `gx-bench`; run files are written as in `crates/gx-bench/examples/play/runs/README.md`. Policy `hbot` (the heuristic bot port) at every seat; the search seat is `policy = "search"` with `[seat.search] strategy = "tree" sims = 32 worlds = 0 max_steps = 32 limit = 4 cpuct = 1.25`. Set `[game] autopay = true` (hbot needs it) and `orders = "cyclic"` so each deck plays each seat. `heuristic` and `hbot` are different registry policies: use `hbot`.

A batch script (kept in `$D`, not in the repository) does the same each time: seeded shuffle of the decks into pods of four, repeated until the process count; one process per pod; writes a run file, the driver's two outputs and a `meta.json` with the commit and the exact command per process. A watchdog kills a pod with no finished game for `max(10 x the median game, 180 s)`, 300 s for search, after saving all-thread stacks. Budget: at most 8 processes (minus 4 while a build runs), `nice -n 15`, read `uptime` first and wait while the load is over 100.

Sizing, 12-21 on a 128-core box at load 40 to 120:

| Mode | One game | A batch |
|---|---|---|
| hbot, all seats | 15 to 25 ms | 40,000 games, 4 processes, ~3 min, ~160 MB of JSON |
| search seat 0, 32 sims | ~0.17 s | 2,400 games, 4 processes, ~6 min |
| search seat 0, 100 sims (the default) | ~0.44 s median | 9,600 games, 8 processes, ~25 min |

Gzip old batches (`find batches -name '*.jsonl' -size +1M -exec gzip {} +`); the analysis reads `.gz`.

**Order of batches.** (1) Mirrors: four copies of one deck at the table, one process per deck, order `0123`, about 6,000 seeds each (~5 min at 6 processes); search-seat mirrors 300 seeds each (~3 min). (2) Mixed pods of hbot for the sweep. (3) The search seat at 32 sims, then at 100. A mirror removes the pod effect, so per-deck numbers compare directly, and it concentrates deck-specific failures.

## 4. Read the analysis

Per batch glob, per deck: turns, decisions per turn, ms per own turn, µs per decision, **engine-only µs per decision**, share of game time, and refreshes, full rebuilds and coarse bumps per turn. Then the tables: pulls and refreshes per view; refreshes by first staler; event kinds that stale views; rollbacks by site; slowest games, turns and decisions; outcomes.

How to read it:

- **Use the engine-only figure.** The bot phase is mostly the harness's store copy (pitfall below), identical for every deck.
- **Robust z**: z of log(value) with the median and 1.4826 x MAD over the decks; flag at |z| > 3.5, and say which factor drives it: more turns, more decisions per turn, or more cost per decision. Compute z within the hbot rows and within the search-seat rows separately. Drop capped and stalled games (`--ended`): a loop game adds ~18,000 decisions to one deck and swamps its mean.
- **Opponents matter as much as the deck.** The engine work charged to a seat's answer includes resolving the other decks' spells and triggers. Fit log(engine µs per decision) on own deck plus the sum of opponent decks and rank by the own-deck term; first run: own 0.97 to 1.21x, opponent up to 1.22x per seat, so a raw per-deck mean over mixed pods mostly measures the pod. Mirrors say the same without a fit.
- **Dirty and rebuilt** is the views table: a full rebuild only at generation 0, 0 owed rebuilds and 0 refresh errors is clean. The signal for a missed delta update is a high share of refreshes that move nothing, or a first staler that is a probe (a rollback) and not a game event.
- Non-ended games are findings of their own: capacity stalls by the kind of buffer that filled, and decision-cap loops by deck and seat.

## 5. Profile the outlier

```sh
# wall-time hotspots: AMD has no LBR, dwarf unwinding fails through libc memmove: read self time
perf record -F 2000 --call-graph dwarf,16384 -o $D/p.data $D/bin/play-plain pod.toml --workers 1
perf report -i $D/p.data --no-children --sort symbol | head
# exact inclusive costs and callers: 3 seeds x 4 orders = 12 games, ~3 min
valgrind --tool=callgrind --callgrind-out-file=$D/cg.out $D/bin/play-plain small.toml --workers 1
callgrind_annotate --inclusive=yes $D/cg.out | grep -E "answered|relist_read|refresh_closure"
```

Always the **plain** binary. Callgrind counts each `rep movs` step, so it overstates memcpy: quote perf for time and callgrind for shape. About 40% of a short run's instructions are deck preparation: read figures under `play::game::drive`. Callgrind the dearest and cheapest mirror and compare the inclusive engine step per decision and its biggest children.

**A hung batch process.** Do not attach: the box has `kernel.yama.ptrace_scope = 1`, so `gdb -p PID` fails ("Could not attach"). The driver's own output file lags by tens of games, so read the last finished game from the counting file, then replay the next seed of that order as gdb's child, capturing the stacks before killing anything:

```sh
timeout -s INT 420 gdb -q -batch -ex run -ex 'thread apply all bt 40' --args $D/bin/play-plain RUN.toml --workers 1
```

At 100 sims a decision-cap loop game runs 40 to 340 s and looks hung; that is a finding, not a hang.

## 6. File

Search first: `gh issue list --search "<words> in:title,body" --state open`; comment on a match, and post the per-deck table on the standing per-deck issue (#4348). Related standing issues the first run touched: #4467, #536, #2925, #2396, #2397, #4899, #4901, #4904, #5260, #537, #594, #2184, #2952, #3217.

- Labels: one area label, `kind/perf` for a cost, `bug` **only** for a wrong result or a stall, `enhancement` for the rest, `needs-spec` (the root groomer sets `ready`), milestone "Speed passes" for perf. Never leave out the area or the milestone.
- Body: the measured numbers, the repro run file (decks by list id, order, seed), the commit, the card-data release, the row hash, the suspect `file:line`, `### PR split` ("to be scoped" is allowed), and for a repro the line that it was confirmed on the plain binary. If the cause is not known, write "needs further investigation" and keep moving.
- Correct a body with `gh api -X PATCH repos/{owner}/{repo}/issues/N -F body=@file` and read it back: `gh issue edit` can lose the edit silently.

## 7. Report

One screen, then the tables. Say "X of Y decks" and name the commit and the card-data release:

- coverage: "12 of 117 precons at least 95% supported; N games on commit C over B batches, by mode";
- per deck (one row each, deck by list id): engine µs per decision as a multiple of the field median, share of game time, refreshes and rebuilds per turn, stall and loop rate, flagged or not;
- bookkeeping: rebuilds and owed rebuilds, refresh share of engine time, share that moved nothing, top three first stalers;
- the biggest costs, each with an issue number and whether it is harness or engine.

First run (12-21, commit 2e05325c65): no robust outlier in any table; mixed pods 0.84 to 1.25x, mirrors 0.70 to 1.65x engine µs per decision (087 dearest, 096 cheapest), tracking the hand-cast relist probe (r 0.85); refreshes ~20% of engine time and 73% of chars refreshes moved nothing (~7%); ~215 mark rollbacks a game, over 95% from the relist probe; 36% of search wall time at 100 sims in 0.65% of games that loop to the decision cap.

## Pitfalls

<details>
<summary>Full numbers: pitfalls seen on the first run, 9 rows</summary>

| Pitfall | Detail |
|---|---|
| harness cost is not engine cost | `play`'s policy seat copies the store and derived data before every bot decision (#6574): ~40% of seat time, equal for every deck, which flattens differences. Rank by the engine phase. The paired harness does not copy |
| counters see effects, not callers | the counters put the relist probe's rollbacks at ~3% of engine time; callgrind showed the probe's own listing walk at 42% of the engine step on 087 (0 on 096). Callgrind the dearest and cheapest mirror before sizing a cause |
| the pod effect | per-deck means over mixed pods move with the opponents: 004 read 0.91x in one set and 1.22x in another. Use mirrors or the fit |
| one slow decision | 10 to 40 ms single decisions on a loaded box are noise; replay gives at most 0.2 ms. Only repeatable figures count |
| coarse clears | look like over-invalidation, but the over-clear counter is about 0: the rollback also bumps facet generations. The waste is the rollback of a probe that left the store unchanged (#6575) |
| rollback attribution | rollbacks in the engine phase are charged to the seat whose answer was stepped, not the deck whose listing ran: per-deck rollback rates are indicative |
| gdb attach | refused under `ptrace_scope = 1`; replay the seed as gdb's child |
| output lag | the driver's own file lags by tens of games; use the counting file to name the last finished game |
| search loops | at 100 sims a loop game takes 40 to 340 s; they concentrate in mirrors (#6577, #6578), so keep capped games out of means and count them separately |

</details>

Also: the counters are exact only with one game at a time per process; the counting build must never be benched or merged; report any number from a loaded box as a ratio to the field median, not as time.
