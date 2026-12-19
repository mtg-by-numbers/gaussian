# Deterministic seeding for bots and drivers

Every pseudorandom number a bot, a search or a driver draws in gaussian is a pure function of the game seed, the seat and the decision ordinal, with no generator state carried between decisions. Carrying no generator means a fork or a replay from any decision restores only those three integers, and every engine in a cross-engine parity run draws the exact same sequence from the same contract. This page compares the pseudorandom options we considered, states the primitive gaussian chose, and measures each option's instruction cost per draw.

![One game seed and a decision ordinal give every stream: the seat seed is the game seed XOR (seat + 1), the decision seed mixes it with the ordinal, and each use draws its own child under a tag.](img/seeding-derivation.svg)

## The options

We evaluated five pseudorandom constructions for bot and driver streams: stateless mixers derived per decision, counter-based generators, and carried-state generators. Every instruction count below is `(I(11M) - I(1M)) / 10M` from `perf stat -x, -e instructions:u` over three runs of [`draw_cost.rs`](../crates/gx-policy/examples/draw_cost.rs), median reported, measured at `36b7d43d`; cycles not measured (machine busy).

![Instructions per 64-bit draw, measured at 36b7d43d: xoshiro256** 14 and PCG64 17, both carrying 32 bytes of state; fmix64 28 and SplitMix64 29, stateless; Philox-4x32-10 104, counter-based.](img/seeding-cost.svg)

<!-- main-table -->

| Option | State carried | Fork and replay behaviour | Instructions per draw | Statistical quality | Cross-language portability |
|---|---|---|---|---|---|
| **SplitMix64 finaliser per decision** (chosen: `seat_seed = game ^ (seat + 1)`; `decision_seed = splitmix64(seat_seed ^ splitmix64(ordinal))`) | 0 bytes | Restore `(game seed, seat, ordinal)`; decision `k` is independent of decisions `0..k-1` | 29 (measured at `36b7d43d`) | Passes TestU01 BigCrush and PractRand; bijective 64-bit finaliser | 6 lines; 64-bit add, xor, shift, mul only |
| **MurmurHash3 `fmix64`** (kept in gorge's [`RootSeed`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/env.go#L53) for redeals; not adopted) | 0 bytes | Restore `(game seed, seat, ordinal)`; decision `k` is independent of earlier draws | 28 (measured at `36b7d43d`) | Passes TestU01 BigCrush and PractRand as a 64-bit avalanche mixer | 5 lines; 64-bit xor, shift, mul only |
| **`xoshiro256**` with carried state** (gaussian's `ChanceSource` in [`rng.rs`](../crates/gx-state/src/rng.rs#L129-L253) and pre-primitive bot seedings) | 32 bytes | Must snapshot or replay every prior draw up to decision `k`; skipping a draw shifts all later ones | 14 (measured at `36b7d43d`) | Passes TestU01 BigCrush and PractRand; 2^256 - 1 period | 15 lines plus 4-step seeding; 64-bit ops only; must serialise 32 bytes |
| **Counter-based (Philox / Threefry)** (key plus counter, no state; measured with Philox-4x32-10) | 0 bytes | Restore `(key, counter)`; random access to any decision `k` | 104 (measured at `36b7d43d`) | Passes TestU01 BigCrush and PractRand; 10-round bijection, 2^128 counter space | 15 lines; 32x32->64-bit widening multiply (or 64x64->128-bit for 4x64) |
| **PCG-style carried state** (measured with PCG64; gorge's game generator in [`rng.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/rng.go#L14) uses PCG) | 32 bytes (128-bit state + increment) | Must snapshot or advance the LCG across every draw up to decision `k` | 17 (measured at `36b7d43d`) | Passes TestU01 BigCrush and PractRand; 2^128 period | 15 lines; needs 128-bit multiply and add (emulated in languages without `u128`) |

Table caption: one 64-bit draw per iteration in [`draw_cost.rs`](../crates/gx-policy/examples/draw_cost.rs), measured at `36b7d43d` (`perf stat -x, -e instructions:u`, median of three runs at N = 1M and N = 11M; cycles not measured (machine busy)). For `SplitMix64` and `fmix64`, each draw runs the two-step decision derivation `mix(seat_seed, ordinal)`; a policy's [`draw`](../crates/gx-policy/src/draw.rs#L19-L23) adds one `child` step with a domain tag and a multiply-shift range reduction.

## Why stateless per-decision derivation wins here

Carried-state generators save 12 to 15 instructions per draw over SplitMix64 decision derivation (14 or 17 versus 29, measured at `36b7d43d`), which is negligible beside a rules transition. What a carried generator costs is state coupling across decisions, forks and engines:

- **Zero generator state on a policy.** A policy owns no generator, so baselines like `Random` carry 0 bytes of per-game memory and every policy stays trivially `Copy` or `Clone` without copying generator state.
- **Random-access forks and replays.** A fork or a replay from decision `k` needs only `(game seed, seat, ordinal)`. Batching, undo marks, search rollouts, or skipping an elided decision cannot shift later draws, unlike a carried generator (such as gorge's per-bot `*rand.Rand` in [`bot.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/heuristic/bot.go#L32)).
- **Shared cross-engine contract.** Adopting the same seat-seed convention ([`env.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/env.go#L46-L48)) and SplitMix64 decision seed ([`search.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/azmcts/search.go#L408)) means every engine in a parity run derives identical numbers from the same three integers, using only 64-bit arithmetic.
- **Pinned in both languages.** One plain-text golden-vector file pins both the Rust primitive and the Go copy, while Philox-4x32-10 pays 3.6x the instructions (104 versus 29, measured at `36b7d43d`) for counter-space width that 64-bit ordinals do not need.

## Domain-separation tags

Every stream derived from a decision seed passes through `child(parent, tag) = mix(parent, tag)` (and `stream(parent, tag, j) = child(child(parent, tag), j)` for indexed families like search sims and redeals). The single source of truth for the tag table lives in [`crates/gx-policy/src/seed.rs`](../crates/gx-policy/src/seed.rs#L79-L99); each tag is its eight-byte big-endian ASCII name, zero-padded, and a test verifies uniqueness against the golden file.

| Tag | Constant | Use |
|---|---|---|
| `SIMULATION` | `0x73696d756c617465` (`"simulate"`) | One search sim (`stream` index: simulation `j`) |
| `REDEAL` | `0x72656465616c0000` (`"redeal\0\0"`) | One redeal of hidden cards (`stream` index: redeal `j`) |
| `CHANCE` | `0x6368616e63650000` (`"chance\0\0"`) | A chance draw supplied by a driver |
| `TIEBREAK` | `0x746965627265616b` (`"tiebreak"`) | Breaking ties between equal-valued options; `canon-heuristic`'s focus opponent (ordinal = turn number) |
| `RANDOM` | `0x72616e646f6d0000` (`"random\0\0"`) | The `random` baseline's choice |

Tags to come (proposed, not built; each lands in `seed.rs` with its `golden/seed.tsv` row in the
change that first draws from it, see the search seat's keys in [`runs/README.md`](../runs/README.md#search-seat-roles-and-layers)):

- `EPSILON` (`"epsilon\0"`): the epsilon walk (`walk_eps`, per mille). The walk policy answers
  every decision, then a draw from the walk decision's seed under this tag replaces the answer
  with a uniform legal index at that chance, so the walk stays a function of the simulation seed.
- No tag for `hbot`'s `rollout_random`: it breaks equal-score ties under `TIEBREAK` from the
  walk decision's seed, as `heuristic` already does.
- No tag for a weighted deal of hidden cards (`belief = "weighted:..."`): it draws from the
  world's own generator, which `REDEAL`'s stream already seeds.

## Seeding a series of games

The seat seed is `seat_seed(game_seed, seat) = game_seed ^ (seat + 1)` ([`seed.rs`](../crates/gx-policy/src/seed.rs#L54-L56)), an XOR of the game seed with a small constant, so the streams of consecutive game seeds overlap:

| Game seed | seat 0 | seat 1 | seat 2 | seat 3 |
|---|---|---|---|---|
| 0 | 1 | 2 | 3 | 4 |
| 1 | 0 | 3 | 2 | 5 |
| 2 | 3 | 0 | 1 | 6 |

Game 2 seat 0, game 1 seat 1 and game 0 seat 2 all draw from stream 3: the streams collide whenever two game seeds differ by the XOR of two seat constants, which with four seats is 1, 2, 3, 5, 6 or 7, so every pair among the first four games shares a stream between some pair of seats. A harness that seeds game `i` with `i` therefore correlates its random arms across games.

So a harness never uses the game index as a game seed. It hashes it, with the primitive already in the contract:

```rust
// The game's seed, never the game's index. `base` separates one series
// (or one arm of an A/B) from another.
let game_seed = splitmix64(base ^ i as u64);
```

`splitmix64` ([`seed.rs`](../crates/gx-policy/src/seed.rs#L29-L34)) is a bijection that spreads the index over all 64 bits, so the low bits of the series' game seeds are unrelated: two games collide only by coincidence of the hash (about six in 2^64 for a pair), and a series replays exactly. The seat-seed formula itself does not change: [`golden/seed.tsv`](../crates/gx-policy/golden/seed.tsv) pins it for this crate and for the Go side, and the overlap is a property of any XOR with a small constant rather than of the primitive, so the rule stays at the harness.

[`crates/gx-policy/tests/random_uniform.rs`](../crates/gx-policy/tests/random_uniform.rs) (`consecutive_game_seeds_would_collide_on_a_seat_stream`) holds the collision and the removal.

The contract states it once: `game_seed(base, game) = splitmix64(base ^ game)` and the base `NUMBERED = 0` ([`seed.rs`](../crates/gx-policy/src/seed.rs#L40-L51)). Every `gx-run` tool names a game by its number and seeds it `game_seed(NUMBERED, n)` in one place, `pair::game::seed_of`: `Live::begin` deals from it, `play` resets every seat with it, `Live::seed` carries it, and each decision seed derives from it. So `pair`, `inspect`, `replay`, `census`, `regret`, `mistakes`, `decisions`, `leaf_screen` and the judge play the same game for the same number, and a `gxgame/1` record still stores the number. [`crates/gx-run/tests/game_seed.rs`](../crates/gx-run/tests/game_seed.rs) checks that no two seats of games 0 to 7 share a stream, which fails with the raw number (8 distinct streams of 32), and that `pair`, `inspect` and the leaf screen's replay agree on one game.

**Re-baseline (#6251, issue #6238).** Until #6251 `gx-run` seeded game `n` with `n` itself. From the commit that merges #6251 on, a seed number names another game: a `pair` result, a record or a `leaf_screen` row quoted by seed from before that commit does not replay on a later build, and an older run and a later run over the same seed range play different games, so they are not paired. Older results stand as measured at their own commits.

**Re-baseline, part 2 (issue #6238).** The other drivers that number their games now seed game `n` with `game_seed(NUMBERED, n)` the same way, and keep the number in what they print: `gx-bench`'s commander set (`cmdr_set`: the `cmdr_mix@4` and `cmdr_tokens@4` rows, `--cmdr-table`), the `play`, `offers` and `audit` binaries, the `policy_cost` example, the deck play path (`playable::play`, `gx-bench --decks … --play N`) and `gx-run`'s `botkit`. From the commit that merges that change on, their seed numbers name other games too, and the two commander-set rows' counts move once (owner decision 2026-12-19: the re-pin is intended). `runs/stall-1994.toml` names the number whose game seed is the store seed the stall was found on, so it replays the same deal. Left on raw seeds, and why:

- The fixed-seed bench worlds (`real_cmdr_game`, `real_cmdr_whole` and the `policy_<name>` rows, seed 3) and the seed loops inside tests: one fixed seed, or a test's own sample, not a numbered series.
- `gx-server` sessions: the seed comes from the client.

**Re-baseline, part 3 (issue #6238).** `xengine`, gaussian's cross-engine dealer, now reads its seed list (`--seed-list`, default `1..=G`) as game numbers: game `g` takes `n = seeds[g % len]` and is dealt, and its seats seeded, from `game_seed(NUMBERED, n)`; its `--digest` line keeps `n`. The start line it writes carries that game seed, and a follower that plays from `--start` (partner B's driver: `deal.seed` in `tools/xengine/third-party/xengine.rs`) takes the seed from the start line, never from its own list, so leader and followers still draw the same `canon-random` streams and play the same deal. Partner B's driver without `--start` (the `fixed` policy's digest runs) deals with its own generator from the listed number and draws nothing random, so it needs no change. From the commit that merges this change on, a lockstep corpus's seed numbers (`tools/xengine/parity/corpus/`, pair `i` plays `i*G+1 ..= i*G+G`) name other deals: the parity standing number moves once, and a start file, trace or answer script recorded before it does not replay.

## Golden vectors

The contract's golden vectors live in [`crates/gx-policy/golden/seed.tsv`](../crates/gx-policy/golden/seed.tsv): a plain whitespace-separated text file (`#` comments, every `u64` formatted as `0x` plus 16 hex digits) covering `tag`, `decision`, `child`, `stream` and `draw` rows across seats `0..3` and boundary ordinals (`0`, `1`, `2^32`, `u64::MAX`). Rust tests in [`crates/gx-policy/tests/seed.rs`](../crates/gx-policy/tests/seed.rs) and `draw_cost --check` embed and recompute every row, and the Go parity adapter's tests read the same file so neither implementation can drift.

Three example rows from [`seed.tsv`](../crates/gx-policy/golden/seed.tsv) (lines 17, 55 and 67):

| Kind | Inputs | Expected output |
|---|---|---|
| `decision` | `game_seed = 0x0000000000000000`, `seat = 0`, `ordinal = 0x0000000000000000` | `seat_seed = 0x0000000000000001`, `decision_seed = 0x08b4fda8c892b50e` |
| `child` | `parent = 0xbcafaede3b341e67`, `tag = 0x73696d756c617465` (`simulation`) | `0x29517eb14c303198` |
| `draw` | `game_seed = 0xdeadbeefcafef00d`, `seat = 2`, `ordinal = 0x64`, `salt = random`, `bound = 10` | `0x0000000000000004` |

## Pre-primitive seedings

Every seeding in `crates/` that predates `gx-policy::seed` as found at `36b7d43d`, its formula, and whether it moves onto the primitive (the source links point at the same code today, with its line numbers checked at `1f5d0c29c`):

| Location | Formula | Status |
|---|---|---|
| [`gx-state/src/rng.rs:157-167`](../crates/gx-state/src/rng.rs#L157-L167) (`Xoshiro256::from_seed`; callers in `gx-server` session/deal and `gx-bench` worlds/driver) | 4-step SplitMix64 from `u64` game seed into 32-byte `xoshiro256**` in the store header | Stays: game `ChanceSource`; `Full` journals and replays feed recorded results via `Tape`, not a seed ([03](hld/03-events-journal.md)) |
| [`gx-server/src/bot.rs:128-132`](../crates/gx-server/src/bot.rs#L128-L132) (`Policy::random`) | `Xoshiro256::from_seed(seed ^ (seat + 1) * 0x9e3779b97f4a7c15)`, carried per-seat state | Native server bot seats (`native-<baseline>`) now use `gx-policy`; the wire bot remains the wire-protocol test |
| [`gx-bench/src/search_sim.rs:543-545`](../crates/gx-bench/src/search_sim.rs#L543-L545) (`random_stream`) | `Xoshiro256::from_seed(seed << 8 \| seat)`, carried per-seat array | Stays: `gx-bench/src` is protected and its random-play trace and bench counts are pinned |
| [`gx-encode/src/kit.rs:500`](../crates/gx-encode/src/kit.rs#L500) (with `Gen` in [`kit/permute.rs:20`](../crates/gx-encode/src/kit/permute.rs#L20)) | `seed ^ (seat << 40) ^ (k + 1) * 0x9e3779b97f4a7c15` into `xorshift64*` | Stays: encoder conformance-kit test utility; `gx-encode` sits below `gx-policy` in the crate graph |

The bot-policy plan counted five pre-primitive seedings, assuming a fixed-policy generator; this audit found four live seedings because BP4's [`gx_policy::Fixed`](../crates/gx-policy/src/fixed.rs) and the earlier fixed policies (`real_game.rs`, `xengine.rs`, `bot.rs` fixed) draw no random numbers. One other occurrence of the golden constant in [`gx-core/src/legal.rs:345`](../crates/gx-core/src/legal.rs#L345) hashes the store header's `rng` words into the legal-list tag rather than seeding a generator.

## What this page does not cover

- **Chance after the deal across engines.** Phase 1 parity runs exclude cards that draw a random result after the deal; unifying post-deal chance streams across engines belongs to phase 2, while single-engine replays already record every `Chance` and `Shuffle` result on a `Tape`.
- **Cryptographic strength.** SplitMix64 is not a cryptographic generator and is not used where unpredictability against an adversary is required. Live server tables draw independent host-entropy seeds for the deal and for bot seats (`Seeds::draw` in [`gx-web/src/table/make.rs`](../crates/gx-web/src/table/make.rs#L15-L38), fed by `gx_server::real::fresh_seed`, which reads `/dev/urandom`), and never reveal the game seed until the game ends.
- **Bot traits, view modes and parity runs.** See the consolidated hub [Bots and policies](policies.md) and its design doc [26 policies](hld/26-policies.md).

## The search determinism contract of other engines' play drivers

The common match vocabulary (see "Match keys" in [`runs/README.md`](../runs/README.md)) rests on two promises that other engines' play drivers state about a search:

1. **Every simulation's seed is a function of its coordinates.** The seed of one simulation derives from `(authority, episode, decision, substep, simulation, player)`: who runs the search, which game (pair) of the series, which decision, which sub-step inside the decision, which simulation of the budget, and which seat searches. Nothing carried between simulations, so a simulation can be rerun alone.
2. **A search leaves the hidden state alone.** The hash of the hidden state (every hand, library and other zone the searching seat may not see) is the same before and after a search, so searching never changes the game that is played.

How gaussian's seeding compares:

<details>
<summary>Full numbers: gaussian's seed per coordinate, 6 rows</summary>

| Coordinate | gaussian today |
|---|---|
| authority | not a coordinate. One run file is one authority; two run files that share a game seed share every stream. |
| episode | the game seed. `play` takes game numbers from the run file's `seeds` (`pairs` and `first_seed` name them) and seeds game `n` with `game_seed(NUMBERED, n)`, so consecutive numbers share no seat stream. |
| decision | the seat's decision ordinal: `decision_seed(game seed, seat, ordinal)` ([`seed.rs`](../crates/gx-policy/src/seed.rs)). |
| substep | not a coordinate. A decision runs one search, so there is nothing to separate; a decision that searched twice (a re-search after a refused answer) would draw the same simulation seeds twice. |
| simulation | `stream(decision_seed, SIMULATION, j)`, and world `w` of that search at `stream(decision_seed, REDEAL, w)` ([`world_seed`](../crates/gx-search/src/determinise.rs)). |
| player | the seat is inside `decision_seed` (`seat_seed = game seed ^ (seat + 1)`). |

</details>

What is missing, in order of cost:

- **The hidden-state hash check.** Every search runs on forks of the root (a world is a redealt fork, `determinise.rs`), so the live store is not written by construction, but no test hashes the hidden state before and after a search. A test that does would turn promise 2 from a design property into a ratchet.
- **A substep coordinate.** Needed only if a decision ever runs more than one search; add it as one more `child` step with its own tag in [`seed.rs`](../crates/gx-policy/src/seed.rs) and a golden row.
- **An authority coordinate.** Needed only when two searchers must share a game seed without sharing streams; today the harness varies the game seed instead.

None of the three changes a seed drawn today: the first is a test, the other two are additive tags.
