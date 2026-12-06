# Cheaper decisions, same games, part 2

[Part 1](23-cheaper-decisions.md) took a decision on the two-seat R/G mirror from 20,473 to
14,884 instructions, measured at `a0b96366d`. Nine more passes have merged since, and each
leaves every game as it was. This page gives each pass, what it cut, its kind of exact change,
its number, and the conditions that number was taken under.

![Each pass since part 1 on its own measure: six bench rows fell 2.2% to 31.4%, 160 search games 19.3%, the search seat 5.7% with the narrow diff and 7.0% more with #2571.](img/27-passes.svg)

Each row is one pass, read on the measure it was taken with. The three
groups count different work, so their numbers are never added together.

<div class="stats cols3"><a class="stat" href="#2-pass-by-pass"><span class="stat-q">Passes merged since part 1</span><span class="stat-v">9</span><span class="stat-u">#2309 to #2571, each exact; plus a build script</span><span class="stat-c">main a0b96366d to 251c86906</span></a><a class="stat" href="#two-program-flags-decided-once-2492"><span class="stat-q">A real game's decision</span><span class="stat-v">&minus;31.4%</span><span class="stat-u">17,454 to 11,971 instructions, real_game@4</span><span class="stat-c">#2492, Callgrind, measured at 111955bda</span></a><a class="stat" href="#a-dynamic-static-condition-rebuilds-ce-only-when-its-reads-moved-2493"><span class="stat-q">Search games</span><span class="stat-v">&minus;19.3%</span><span class="stat-u">4,341 G to 3,501 G instructions, 160 games</span><span class="stat-c">#2493, perf stat, measured at 111955bda</span></a><a class="stat" href="#a-second-copy-answers-early-and-a-listing-per-casting-flag-2535-2547-2554"><span class="stat-q">One legal listing, eight seats</span><span class="stat-v">2,007</span><span class="stat-u">instructions, from 2,447 at its worst and 2,300 before the regression</span><span class="stat-c">#2535 and #2547, measured at 76a07587e and 44ac20cc8</span></a><a class="stat" href="#the-narrow-diff-2555"><span class="stat-q">The search seat, #2555</span><span class="stat-v">&minus;5.68%</span><span class="stat-u">instructions, the narrow diff, #2555</span><span class="stat-c">Callgrind, measured at 81a3d865b, 16 games</span></a><a class="stat" href="#the-forced-ask-skip-and-a-one-object-read-2571"><span class="stat-q">The search seat, #2571</span><span class="stat-v">&minus;6.97%</span><span class="stat-u">instructions, the forced-ask skip and a one-object read</span><span class="stat-c">measured at 06ddde5af; 32 of 32 games the same</span></a></div>

### How the numbers were taken

Every gain is an instruction count, taken from a pull request body, a commit or the notes of the
search-seat work, with its measure, workload and base commit. Nothing was measured again for
this page. "The same game", the six kinds of exact change and the four checks are part 1's
([sections 1 to 3](23-cheaper-decisions.md#1-what-the-same-game-means)). Main is read at
`19732712d`.

## 1. Three measures, not one

Part 1 used one measure throughout. The passes since aimed at different work, so they were
measured three ways.

| Measure | It counts | Workload | Used by | Watch for |
|---|---|---|---|---|
| Part 1's: `perf stat` on the `play` runner | user instructions a decision | two seats, R/G mirror and FDN pair A, 200 seeds by 4 seat orders, uniform random seats, no journal | rounds 1 and 2; no pass since | seats that do not search; a short run subtracted for start-up |
| The gated bench rows | Callgrind instructions a unit | fixed positions and two real-card games, `tools/bench/run.py --no-cache-sim`, release build | #2309, #2318, #2492, #2535, #2547 | few cards: a change needing a card they lack shows nothing (#2493), and copies in hand flatter a listing (#2535) |
| The pair harness, whole process | `perf stat` user instructions | one search seat against three `hbot` seats, 160 games; two policies, 400 games | #2493 | start-up is inside it; the gain lands unevenly across games |
| The pair harness, search seat | Callgrind instructions in `SearchArm::answer` | one search seat against three `hbot` seats, 16 games | #2555 and #2571 | one process a seed, so few games |

- **A bench row is one unit of fixed work:** one listing, one fork, one decision of a fixed
  game, run at two counts with the difference divided by the units, so start-up cancels
  ([methods](../bench/methods.md)). The merge queue flags a row that grows past 2%.
- **A pair run plays whole games,** so a change saves only where a game reaches it. #2493 cut
  four of eight 20-game chunks by 24% to 52%, and moved the other four by under 0.3%.
- **One change can read very differently on two measures.** #2535 cut `legal@8` by 14.5%,
  measured at `76a07587e`, because the bench hand holds copies of one card. On the real
  Commander game, whose hands hold none, it moved 0.12%, the wrong way, as code placement. So
  two measures are never added; two passes on one row, each on its own base, are read in
  sequence only where the page says so.

Instruction counts hold on a loaded machine and time does not. They can still mislead:
Callgrind counts a `rep movsb` copy a byte at a time (the #2318 fold below). Wall time is used
only on a quiet, pinned core, where layout is the point, as for the profile-guided build.

## 2. Pass by pass

Seven passes on the bench rows and whole search games merged between part 1 and `251c86906`,
in merge order below; three paid back a cost another change had added. The other two, #2555 and
#2571, are measured on the search seat, in [section 4](#4-passes-on-the-search-seat).

### Row moves in a redeal (#2309)

A search builds a world for each simulation: it deals every opponent's hidden cards again.
[#2243](https://github.com/mtg-by-numbers/gaussian/pull/2243), merged the night of part 1's last
round, lets a dealt card's `chars` row move with the card; the first pull in a world fell 90%.
[#2309](https://github.com/mtg-by-numbers/gaussian/pull/2309) made the move itself cheaper.

- **What it cut.** An equal row is skipped before anything is decoded. A new row is the root's
  bytes with two fields patched. The facts a move tests are built once per redeal, not once per
  pair. The walk over pinned slots reads two fields and stops at the highest slot ever used.
- **Kind.** Compare encoded bytes first: the `chars` codec gives each entry one byte string.
  The facts built once are "skip work whose inputs did not move".
- **Measured.** `search_redeal_cmdr@4` (one fork, deal and move), Callgrind on one box: 286,126
  to 261,992 instructions a world, &minus;8.4%, measured at `b506f0116`.
- **Same games.** `moved_rows_equal_marked_rows`, `a_moved_world_plays_the_same` and the seven
  `adopt_rows` tests pass unchanged; a mutant that skips the write fails
  `a_row_moves_within_a_library`.

### The fork copies live index rows only (#2318)

[#2278](https://github.com/mtg-by-numbers/gaussian/pull/2278) widened the `chars` entry from 48
to 56 bytes, so a fifth subtype fits ([#1994](https://github.com/mtg-by-numbers/gaussian/issues/1994)).
The owner accepted its cost, `fork@4` +5.26% and `trigger_wipe@4` +1.61% (measured at
`e2cddfb21`), on condition that it be paid back.
[#2318](https://github.com/mtg-by-numbers/gaussian/pull/2318) is that payback.

- **What it cut.** The fork copies the rows of `repl_index` and `trig_index` only below the
  highest live bit of either, not all 2.5 KB and 5 KB. Finding last known information reads an
  image's old reference from its first four bytes, and decodes the 72-byte record on a match.
- **Kind.** The fork skips work whose inputs did not move: each index zeroes a row when its live
  bit clears, so every row past the mark is zero in both. The find compares encoded bytes first.
- **Measured.** Callgrind on one box, measured at `328a399a4`: `fork@4` 63,995 to 52,332,
  &minus;18.2%, 8,464 under the 60,796 it read before #1994. `trigger_wipe@4` 659,570 to
  657,765, &minus;0.27%: its target was not met.
- **Same games.** `fork_extent` asserts no entry above the live set is ever non-zero, and that a
  fork equals a whole copy.

### Two program flags decided once (#2492)

The gated rows took a step on 12-04. Two flag methods, "has an aftermath card" (#2225, +5,065
instructions a decision of `real_game@4`) and "has a read-ahead saga" (#2190, +448), scanned
every card of the program on each call (as #2492 counts them, measured at `111955bda`).

- **What it cut.** Both are fixed when the program is built, so
  [#2492](https://github.com/mtg-by-numbers/gaussian/pull/2492) computes each once.
- **Kind.** Skip work whose inputs did not move: the program never changes during a game.
- **Measured.** Callgrind, measured at `111955bda`: `real_game@4` 17,453.6 to 11,970.5,
  &minus;31.4%; `real_cmdr_game@4` &minus;5.1%; `search_sim_d8_mark@4` &minus;21.2%.
- **Same games.** Byte-identical result files and summary lines before and after: 160 search
  games (seeds 301 to 340) and 400 two-policy games (seeds 1 to 100).

### A dynamic static condition rebuilds `ce` only when its reads moved (#2493)

Counters in the derived-state pull found this while [One turn ahead](26-one-turn-ahead.md#5-what-the-measuring-fixed)
measured search games. In 16 games there were 21.3 million pulls and 1.47 million rebuilds of
`ce`, the effects table; one condition forced 1.24 million, and only 92,665 changed an entry.

- **What it cut.** Two conditions on the host's controller being the monarch had no class, and
  an unclassified condition rebuilds at every pull. Now they have one: the monarch seats are
  recorded in the `ce` header at each build and compared at the next pull. "This is untapped" and "this is
  attacking" count a tapped or combat dirty bit only on a slot whose card has such a static.
- **Kind.** Skip work whose inputs did not move, with every input named; the monarch belongs to
  a seat, not a slot, so it lives in the header. `derived` holds other header bytes; the
  table's entries are the same.
- **Measured.** `perf stat` user instructions, whole pair-harness processes, measured at
  `111955bda` with #2492 in both: the search arm over 160 games 4,340.9 G to 3,501.4 G,
  &minus;19.3%; two policies over 400 games 301.0 G to 278.8 G, &minus;7.4%. No bench row plays
  such a static, so the rows moved 0.1% or less. The two passes together took the search arm
  from 4,375 G to 3,501 G.
- **Same games.** Byte-identical results on the same 560 games as #2492.
  [#2507](https://github.com/mtg-by-numbers/gaussian/pull/2507) added nine cases and a random
  walk of 6 seeds by 600 steps, some under a rolled-back mark, each step compared with a rebuild
  from a zeroed `derived`.

### A second copy answers early, and a listing per casting flag (#2535, #2547, #2554)

Issue [#2523](https://github.com/mtg-by-numbers/gaussian/issues/2523) came from the gate's
baseline: `legal@8` +6.4% and `transition@8` +2.8% between `448e20c08` and `ea42fb18f` (measured at `ea42fb18f`). A bisect
found four casting-rule merges: #2462 +59, #2469 +60, #2431 +2 and #2481 +26 on `legal@8`.
None runs new work on the bench program, which has no casting records; the cost was code in the
cast listing's per-card prologue, about 8 instructions for each card in hand per merge.

![legal@8, measured at 448e20c08 and at each merge after it, rose from 2,300 to 2,447 over four rule merges; then #2535 took it to 2,091 and #2547 to 2,007.](img/27-legal8.svg)

- **#2535, what it cut.** A second copy of a card read the spell, copied it and checked its
  fused cost before it asked the listing's memo. Now it asks first. A refused card answers at
  once, and so does a card whose targets are players only, once one copy has found them.
- **#2535, kind.** Skip work whose inputs did not move: the memo's answer is a function of the
  card and the face, `ok && feasible_again(spell)` before and after.
- **#2535, measured.** Callgrind, measured at `76a07587e`: `legal@8` 2,447.0 to 2,091.0,
  &minus;14.5%; `transition@8` 6,166.3 to 5,842.7, &minus;5.2%. Both end below `448e20c08`.
- **#2547, what it cut.** `castable_card` takes a constant parameter set from `has_casting` once
  per listing. Without casting records, the turn bound, the surcharge, the required-cost copy and
  the alternative-cost fallback are compiled out.
- **#2547, kind.** Inline, or change a layout: a fast path equals the slow path under a stated
  condition, no casting records, and every other program takes the full path.
- **#2547, measured.** Callgrind, measured at `44ac20cc8`: `legal@8` 2,092.0 to 2,007.0,
  &minus;4.06%; `transition@8` &minus;1.34%; `real_game@4` &minus;0.71%; `real_cmdr_game@4`
  +0.02%. Seven distinct cards in hand, on a local harness: 5,913 to 5,728 a listing. Read in
  sequence with #2535 (bases 2,091 and 2,092), `legal@8` went from 2,447 to 2,007.
- **#2554, what it cut.** Every real deck has some card with casting records, so
  [#2554](https://github.com/mtg-by-numbers/gaussian/pull/2554) chooses per card: a face with no
  casting records takes the lean test. Its kind is #2547's at the grain of one face.
- **#2554, measured.** Callgrind, measured at `905d6f79f`: `real_cmdr_game@4` 23,872.1 to
  23,353.3, &minus;2.17%; `legal@8` 2,008.0 to 2,009.0, as the bench has no casting records.
- **Same games.** By tests for all three: gx-core, the scenario corpus, the encoding conformance
  test and the bench's stand-in, memo and listing tests. No pair run was made.


### The profile-guided build, as a script (#2291)

Part 1 left [profile-guided builds](23-cheaper-decisions.md#profile-guided-builds) as an option.
[#2291](https://github.com/mtg-by-numbers/gaussian/pull/2291) made it an opt-in script,
`tools/repro/fast.sh`, trained on seeds no bench plays. `--check` plays 100 two-seat and 20
four-seat games with both builds and fails unless the rows are byte-identical. Only the code's
layout moves, so it is none of the six kinds. Part 1's numbers stand (23% to 32% more games a
core-second, at `1958b659f`); the gate measures the plain release build.

<details>
<summary>Full numbers: every pass, every row, 20 rows</summary>

Callgrind rows are instructions a unit from `tools/bench/run.py --no-cache-sim`. Each pass's
before and after come from one machine and one base.

| Pass | Row or run | Before | After | Change | Measure | Base |
|---|---|--:|--:|--:|---|---|
| #2309 | `search_redeal_cmdr@4` | 286,125.9 | 261,992.0 | &minus;8.4% | Callgrind | `b506f0116` |
| #2318 | `fork@4` | 63,995.0 | 52,332.0 | &minus;18.2% | Callgrind | `328a399a4` |
| #2318 | `trigger_wipe@4` | 659,570.2 | 657,765.2 | &minus;0.27% | Callgrind | `328a399a4` |
| #2492 | `real_game@4` | 17,453.6 | 11,970.5 | &minus;31.4% | Callgrind | `111955bda` |
| #2492 | `real_cmdr_game@4` | 23,792.0 | 22,569.0 | &minus;5.1% | Callgrind | `111955bda` |
| #2492 | `search_sim_d8_mark@4` | 260,599.7 | 205,302.8 | &minus;21.2% | Callgrind | `111955bda` |
| #2493 | search arm, 160 games | 4,340.9 G | 3,501.4 G | &minus;19.3% | `perf stat`, whole process | branch off `111955bda` |
| #2493 | two policies, 400 games | 301.0 G | 278.8 G | &minus;7.4% | `perf stat`, whole process | branch off `111955bda` |
| #2535 | `legal@8` | 2,447.0 | 2,091.0 | &minus;14.5% | Callgrind | `76a07587e` |
| #2535 | `transition@8` | 6,166.3 | 5,842.7 | &minus;5.2% | Callgrind | `76a07587e` |
| #2535 | `legal@4`; `transition@4` | 2,454.0; 7,301.2 | 2,098.0; 6,977.1 | &minus;14.5%; &minus;4.4% | Callgrind | `76a07587e` |
| #2535 | `real_game@4`; `real_cmdr_game@4` | 12,062.9; 23,506.3 | 12,062.5; 23,534.8 | 0.0%; +0.12% | Callgrind | `76a07587e` |
| #2547 | `legal@8` | 2,092.0 | 2,007.0 | &minus;4.06% | Callgrind | `44ac20cc8` |
| #2547 | `transition@8` | 5,843.8 | 5,765.5 | &minus;1.34% | Callgrind | `44ac20cc8` |
| #2547 | `legal@4`; `transition@4` | 2,099.0; 6,974.9 | 2,014.0; 6,897.5 | &minus;4.05%; &minus;1.11% | Callgrind | `44ac20cc8` |
| #2547 | `real_game@4`; `real_cmdr_game@4` | 12,062.3; 23,536.3 | 11,977.0; 23,541.0 | &minus;0.71%; +0.02% | Callgrind | `44ac20cc8` |
| #2547 | seven distinct cards in hand, local harness | 5,913 | 5,728 | &minus;3.1% | Callgrind a listing | `44ac20cc8` |
| #2554 | `real_cmdr_game@4` | 23,872.1 | 23,353.3 | &minus;2.17% | Callgrind | `905d6f79f` |
| #2554 | `legal@8`; `transition@4` | 2,008.0; 6,914.2 | 2,009.0; 6,912.2 | +0.05%; &minus;0.03% | Callgrind | `905d6f79f` |
| #2243 | a world and its first pull, 10 roots by 10 worlds | 647.3 k | 332.1 k | &minus;48.7% | Callgrind, local harness | before part 1 |

The #2309 and #2318 pull requests say both counts came from one box. The others do not name
the machine; Callgrind and `perf stat` instruction counts do not depend on its load.

</details>

<details>
<summary>Full numbers: tried and not kept, 2 rows</summary>

| Pass | Tried | Result |
|---|---|---|
| #2318 | copy the large regions in 1 KiB pieces | 70% fewer counted instructions on `fork@4`, and 300,000 forks 14% slower (0.48 s to 0.55 s), measured at `328a399a4`: Callgrind counts `rep movsb` a byte at a time |
| #2547 | a cold, never-inlined helper per card | `real_cmdr_game@4` +0.75%, measured at `44ac20cc8`: that program has casting records and paid a call per card |

</details>

### Part 1's options, where they stand

| Option in part 1 | Where it stands |
|---|---|
| [An incremental listing](23-cheaper-decisions.md#an-incremental-listing) | On a local branch, not on main. Its notes, measured at `fd59f698a`: &minus;14.6% instructions a decision in four-seat Commander, +15.8% on the two-seat R/G mirror, to be fixed before two-seat games use it. |
| [Profile-guided builds](23-cheaper-decisions.md#profile-guided-builds) | An opt-in script, #2291. |
| [Narrower `ce` record walks](23-cheaper-decisions.md#narrower-ce-record-walks) | Not built. The narrow diff, #2555, is another case: a removed static, not a record. |
| [A pass without its savepoint](23-cheaper-decisions.md#a-pass-without-its-savepoint) | Not built: failure atomicity is the owner's call. |
| [A lazy replacement-index pull](23-cheaper-decisions.md#a-lazy-replacement-index-pull) | Unchanged: it needs its own input stamp first, a design decision. |

## 3. The search seat

[One turn ahead](26-one-turn-ahead.md#4-what-a-game-costs-and-where-the-time-goes) found that the
search is 99% of a search game: 0.83 core-seconds a game at 100 simulations, against 0.008 for
`hbot` at every seat. So the loop now measures the search seat itself.

### The measure

- **The run.** The pair harness (`gx-run`'s `pair` example): the default tree arm,
  `search-tree-100-settle-hbot`, against three `hbot` seats, on the four m1 lists with stand-ins.
  Seeds 331 to 334, the search seat in each chair once: 16 games and 27,763 decisions.
- **The count.** Callgrind, one process a seed, instructions inside `SearchArm::answer`
  inclusive, summed over the seeds. Loading the cards, about 56 G a process, is outside it.
  The `hbot` seats are about 0.2% of play.
- **Why Callgrind.** The machine is shared, and its load ran 75 to 88. Two builds with the same
  search code differed by 22% in user time, measured at `81a3d865b`.
- **Same games.** Result files hold aggregates only, so a local harness patch, not on main, adds
  two hashes a game: one over each decision's seat, kind, option count, frame and answer, then
  the winners and a fingerprint of the final store; one over each search's outcome. All games
  must match on both.
- **The base.** Main at `81a3d865b`: 220.70 G instructions over the 16 games. #2571 was
  measured on `06ddde5af` (220.995 G); each comparison uses one base.

### Where the instructions go

![Measured at 81a3d865b: by phase, replaying known tree paths is 58% of a search seat's instructions; by kind, legal listings are 39.6% and hbot's asks 17.4%.](img/27-search-seat.svg)

- **Most searches are trivial.** At 2,759 of 3,753 the root had one candidate; together they
  cost under 1%. The rest run 63.5 simulations each, 63,161 in all, and the gap stop ended 977
  of 994.
- **Every simulation builds a world and replays its path from the root:** 66,914 world builds
  at 590 k instructions each (measured at `81a3d865b`), and 219,672 tree edges replayed against
  57,843 new ones.
- **Most walked decisions are forced passes,** a priority pass with one legal action: 952,532 of
  1,086,570 (87.7%). Each still pays a listing and an `hbot` ask.
- **`hbot` decodes 46.7 objects an ask,** 232 instructions each: 95.6 million decodes, 10.0%,
  measured at `81a3d865b`. The tree's own bookkeeping is 0.2%.

The phase split comes from a local probe build's markers (0.05% of the count). Plays on tree
edges are split between replayed and new edges by count, so those two shares are estimates. The
shares predate #2555, which took world builds from 17.9% to 13.4%.

<details>
<summary>Full numbers: the search seat at 81a3d865b, 12 rows</summary>

| Part | Callgrind count | Share of the search seat | Calls |
|---|--:|--:|--:|
| Seed 331; 332; 333; 334 | 58.57 G; 39.60 G; 74.06 G; 48.47 G | n/a | 4 processes |
| The root of each search, world 0 included | 2.30 G | 1.04% | 3,753 |
| World builds | 39.48 G | 17.90% | 66,914 |
| The walk after a replayed edge | 96.02 G | 43.53% | 219,672 |
| The walk after a new edge | 28.87 G | 13.09% | 57,843 |
| Plays on tree edges | 39.50 G | 17.9% | 277,515 |
| Leaves: settle and value | 15.52 G | 7.04% | 63,161 |
| All `hbot` asks | 38.33 G | 17.38% | 2,047,797 |
| Asks at a forced pass | 15.07 G | 6.83% | 952,532 |
| `SeatView::object` | 22.14 G | 10.03% | 95,605,685 |
| All legal listings | n/a | 39.56% | n/a |
| The characteristics closure refresh | n/a | 30.50% | n/a |

The seed row, `SeatView::object`, the listings and the refresh are read from plain main. The
phase and ask rows are read from the probe build, whose markers make it 0.05% cheaper (220.58 G).
The walk rows include the one-candidate points they play through and the asks there, so rows
overlap.

</details>

## 4. Passes on the search seat

![The narrow diff took the search seat 5.68% lower and #2571 6.97%; local prototypes reach 14.23% together; 50 and 25 simulations cost 0.525 and 0.209 of 100.](img/27-exact.svg)

### The narrow diff (#2555)

When a static that defines its own object's characteristics from a count went away, `ce` called
the change wide and `chars` walked every slot; a redeal does this whenever it moves such a
hidden card. At world builds, nine slot walks in ten came from a refresh widened to every slot
(49.94 M of 54.89 M), mostly by this rule.
[#2555](https://github.com/mtg-by-numbers/gaussian/pull/2555) merged as `d67835df6`.

- **What it cut.** One condition in `ce/delta.rs`: such a removal is now narrow. Its source is
  walked, and whatever still counts is walked by the existing counted path.
- **Kind.** Skip work whose inputs did not move. Such an ability applies to its own object only
  (CR 604.3, 613.3), so its removal changes one slot.
- **Measured.** At `81a3d865b`, seeds 331 to 334: 220.70 G to 208.16 G, &minus;5.68%; world
  builds fell from 17.9% of the search seat to 13.4%. Over eight seeds (331 to 334 and 301 to
  304), measured at `b9bfe3d46`: &minus;5.55%, 2.4% to 7.5% by seed. No gated bench row moved.
- **Same games.** At `e433b70f9`, result files byte-identical on 32 games (the same eight
  seeds). A probe walked every slot again after each affected refresh: 133,861 refreshes and
  53,959,912 slots, none different. A random walk at four and eight seats checks every event
  against a rebuild from a zeroed `derived`.

<details>
<summary>Full numbers: the narrow diff, 4 rows</summary>

| Run | Before | After | Change |
|---|--:|--:|--:|
| Search seat, seeds 331 to 334 and 301 to 304, base `b9bfe3d46` | 404.08 G | 381.66 G | &minus;5.55% |
| its characteristics refresh | 78.76 G | 59.49 G | &minus;24.5% |
| its first listing in each new world | 46.33 G | 25.72 G | &minus;44.5% |
| Search seat, seeds 331 to 334, base `81a3d865b` | 220.70 G | 208.16 G | &minus;5.68% |

</details>

### The forced-ask skip and a one-object read (#2571)

[#2571](https://github.com/mtg-by-numbers/gaussian/pull/2571) merged as `251c86906` with both changes.
87.7% of the decisions a walk answers are a priority pass with one legal action, and each still
asked `hbot`, which built a seat view and decoded every object.

- **What it cuts.** A policy gets a hook, `Policy::forced`, whose default is "no". A policy that
  says yes updates its memory exactly as `choose` would, and the walk answers 0 without asking.
  The `chars` pull the ask would have made still runs. The heuristic and `hbot` say yes at a
  priority decision. Separately, `hbot` reads one listed object by its position instead of
  building every object before it.
- **Why it is exact.** With one legal action, the walk's clamp answers 0 whatever `choose`
  returns, and `choose` sees the view read-only. So a skipped ask could change only the policy's
  memory, which the hook updates as `choose` does. A test plays whole games twice, asking and
  with the hook, and compares the memory after every decision.
- **Kind.** A new one: skip a call whose answer is already fixed, and keep its one side effect.
  The one-object read is "skip work": the objects before the wanted one were thrown away.
- **Measured.** Callgrind, measured at `06ddde5af`, seeds 331 to 334: 220,995,180,726 to
  206,088,780,693 for the skip (&minus;6.75%), 220,489,314,357 for the one-object read
  (&minus;0.23%), and 205,583,608,509 for both (&minus;6.97%). `hbot` asks fell from 2,047,797
  to 1,095,265, exactly the 952,532 forced walk decisions, about 15.6 k instructions each by
  division.
- **Same games.** Per-game hashes equal for every arm: 16 of 16 games on seeds 331 to 334 and
  16 of 16 on 301 to 304.

[Page 17](17-search-knobs.md) turned down a skip like this at 1.8%, when the walk policy was the
heuristic. With `hbot` walking, the asks cost nearly four times as much.

**Tried and not kept: one decode shared with the fallback.** `hbot` asks the heuristic first,
and both decode objects. Sharing one decode saved 0.39% of the search seat, with 17% fewer
decodes, measured at `06ddde5af` with every hash equal: `hbot`'s board fill already holds 92.7%
of the decodes in one pass. That is under the 1% bar, so it was dropped.

## 5. How far exact changes go

A plan for a search seat five times cheaper measured what exact changes can reach here. Its
prototypes are local, each measured at `81a3d865b` with the per-game hash on the same 16 games.

- **Play permits by reference:** &minus;3.71%, the cost of the two calls it removes. Every
  listing zeroed a 2.8 KB array of filter rules when a deck had a play permit, and copied rules
  out of it; the prototype keeps an index and reads the rule from the program.
- **One-code points skip the probe ask:** &minus;4.84%, by subtraction. With one searchable code,
  the probe's ask cannot change the one candidate. `hbot` asks fell from 2,047,797 to 1,406,135.
- **The narrow diff and both prototypes together:** 220.70 G to 189.30 G, &minus;14.23%, with
  per-game hashes equal on 32 games.
- **A profile-guided build** leaves 0.887 of the rest on seeds 331 and 332 (98.17 G to 87.08 G),
  trained on seeds 401 and 402, with hashes equal on the 16 games.

The plan reads exact changes as reaching about 1.7 to 2.0 times cheaper, an estimate: about half
is measured above, and the rest comes from profiles. Five times needs a change to play. On the
same seeds, measured at `81a3d865b`, 50 simulations cost 0.525 of 100's instructions per searched
decision and 25 cost 0.209; the games differ, so these are not exact.

**The paired test.** One seat at 50, 35 or 25 simulations against three at 100, all
`search-tree-<N>-settle-hbot`, on the m1 lists with stand-ins: seeds 2401 to 2700 by four seat
rotations, 1,200 games an arm, cap 8000, a release build of main at `302624fe5`. The bar, set
before the run: the lower 95% bound of the win share (a mean over 300 seed blocks) above 0.23.

| Simulations | Wins of 1,200 | Win share, even 0.25 (95%) | Mean place, even 2.5 (95%) | Passes |
|---|--:|---|---|---|
| 50 | 279 | 0.233 (0.216 to 0.249) | 2.518 (2.481 to 2.556) | no |
| 35 | 280 | 0.233 (0.216 to 0.251) | 2.534 (2.497 to 2.570) | no |
| 25 | 280 | 0.233 (0.215 to 0.251) | 2.539 (2.500 to 2.578) | no |

No game was capped or stalled. No arm clears the bar, so fewer simulations are not shown to play
as well as 100: each sits about 0.017 under even, and with intervals of about ±0.017 the test
cannot tell 50 from 25. Accepting that loss or running more games is the owner's call, and this
page does not make it. Until then, exact changes stay at about 1.7 to 2 times cheaper, and the
rest of five times waits on that decision.

## 6. The loop

Every pass here went round one loop, on a measure from [section 1](#1-three-measures-not-one).

![Measure, find the cost, change one thing and name its kind, check the games, measure again; keep it only if it is exact and fewer.](img/27-loop.svg)

1. **Measure on a fixed workload,** naming the base commit, the command and the seeds.
2. **Find the cost** with Callgrind's inclusive counts, a sampling profile, counters in a local
   build, or a bisect over the merges when a gated row moved.
3. **Change one thing, and name its kind** in the commit, citing the code that makes it exact.
4. **Show that the games are the same:** byte-identical result files, per-game hashes, the
   oracles, or a rebuild from zero after every step. A change with no proof is not kept.
5. **Measure again** with the same command, base and machine. Keep the change only if the count
   fell; otherwise drop it and write down why.

<details>
<summary>Where it lives</summary>

Paths at `19732712d`, under `crates/` unless said.

- `gx-view/src/chars/adopt.rs`: rows that move in a redeal (#2243, #2309).
- `gx-state/src/fork.rs`: the live-row fork; `gx-state/src/event/emit/triggers.rs`: the last-known-information find (#2318).
- `gx-bench/src/real/faces.rs`, `gx-bench/src/real/saga.rs`: the two program flags (#2492).
- `gx-view/src/derive/dynamic.rs`, `gx-view/src/ce/quiet.rs`; `gx-view/tests/dynamic_quiet.rs`: the dynamic-condition classes and their tests (#2493, #2507).
- `gx-core/src/control/cast/list_help.rs` (`copy_again`) and `gx-core/src/control/cast/castable.rs`: the cast listing (#2535, #2547, #2554).
- `tools/repro/fast.sh`: the profile-guided build (#2291).
- `tools/bench/run.py`, `docs/hld/spec/bench-baseline.json`: the bench rows and their gate.
- `gx-run/src/pair/`: the pair harness and its search arm; `gx-search/src/sim/walk.rs`: the walk and #2571's forced-ask skip; `gx-policy/src/lib.rs`: the `Policy` trait and its `forced` hook (#2571).
- `gx-view/src/ce/delta.rs` (`narrow_gone`): the narrow diff (#2555); `gx-view/tests/w9_counted_gone.rs`: its random walk.

</details>

## References

- [Part 1](23-cheaper-decisions.md): "the same game", the six kinds of exact change, the four
  checks, rounds 1 and 2. [Methods and data](../bench/methods.md) for the bench rows.
- [One turn ahead](26-one-turn-ahead.md): what a search game costs, and the defects measuring it
  found, #2492 and #2493 among them.

- Issues [#2184](https://github.com/mtg-by-numbers/gaussian/issues/2184) (a decision's cost),
  [#2523](https://github.com/mtg-by-numbers/gaussian/issues/2523) (the `legal@8` regression) and
  [#1994](https://github.com/mtg-by-numbers/gaussian/issues/1994) (capacity stalls).
