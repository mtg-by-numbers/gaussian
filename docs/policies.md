# Bots and policies

A **policy** answers one decision for one seat from what that seat may know. **Drivers** own everything else: stores, stepping, seeds, forks, batching and counts. **Parity runs** play the same shared deals on four engines to find where rules disagree and pin performance comparisons to identical games.

![Who owns what: drivers own the games, the seeds, forks and counts and step the engine; a policy sees only a seat view, a pending decision and a context and answers with an index.](img/policies-architecture.svg)

Nine registered baseline policies live in `gx-policy::registry` (`first`, `random`, `fixed`, `fixed-commander`, `heuristic`, `hbot`, `hbot-v1`, `hbot-v3`, `coverage`). No parity run yet: parity figures arrive at publish time from `parity.json` and are never committed to tracked files.

## Where to start

This page is the consolidated entry point for bots, seeding, state encoding, policy cost and cross-engine parity:

- **[Writing a bot and registering it](bot-howto.md):** the how-to for an author, in the tree and from a crate of your own: a bot that inherits from the default bot, the registry lines and tests, the paired harness, an encoder held to the kit, the evaluation interface and what is still planned.
- **[Using, training and plugging in a net](net-howto.md):** step-by-step commands to seat a `.gxn` net, record `.gxtrain.zst` corpora and train with `gx-train`, export from PyTorch to `gxnet/2`, implement a custom Rust `Model`/`Arch`, or connect an external GPU/Python model over `UdsBatchClient` or `gx-spellbench`.
- **[The search bot and its nets](search-bot.md):** the search seat and the nets on main, its knobs and how to run it, which measurements to trust, and the open hypotheses with the experiment that settles each.
- **[Policies design](hld/26-policies.md):** the `gx-policy` contract, policy-versus-driver boundary, canonical decisions and how gaussian compares with gorge.
- **[Seeding](seeding.md):** the stateless SplitMix64 decision-seed primitive, domain-separation tags, golden vectors and instruction cost per draw.
- **[Encoders](hld/22-encoders.md#built-today-the-rows1-layout):** exact `SeatView`, `FullView`, `rows/1` encoder blocks and option decoding; the canonical-decision contract is in [Policies design](hld/26-policies.md#canonical-decisions).
- **[Policy cost](policy-cost.md):** measured Callgrind instructions per decision and whole-game `Replay` differencing for each baseline.
- **[Parity runbook](../tools/xengine/runbook.md):** commands to build all four engines and run the parity and timing suite on a quiet box.
- **[Benchmarks](bench/README.md)** and **[methods](bench/methods.md):** whole-engine instruction counts and cross-engine speed comparisons.

## What a bot is

Every bot implements one trait in `gx-policy` ([`crates/gx-policy/src/lib.rs`](../crates/gx-policy/src/lib.rs)):

```rust
pub trait Policy {
    fn info(&self) -> &'static Info;
    fn reset(&mut self, seed: u64, seat: u8);
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
    fn note(&self) -> obs::Note {
        obs::Note::NONE
    }
    fn forced(&mut self, kind: DecisionKind) -> bool {
        false
    }
}
```

| Part | Contract |
|---|---|
| Input | `&SeatView` (what the answering seat may know), `&Pending` (legal action codes in canonical order) and `&Ctx` (`seed`, `seat`, `ordinal`, `turn`) |
| Output | one `u16` index into `p.codes`, clamped by `gx_policy::answer` (`0` is always legal) |
| Randomness | stateless `gx_policy::draw(cx, salt, bound)` only ([Seeding](seeding.md)); never a carried generator |
| Memory | fixed-size per-game state declared in `Info::memory_bytes`, cleared by `reset`, and `Clone` for forking drivers |
| Forced | `forced(kind)` is offered a decision with one legal action: `true` when the bot has updated its memory exactly as `choose` would have there, and the driver answers 0 without building a view or asking; the default `false` asks as usual. `heuristic` and `hbot` take a priority decision whose only action is the pass (CR 117.3d), which is most of a search walk's decisions; a wrapper forwards it or keeps the default |

Hidden information is enforced by the type system: `SeatView` keeps its store board private, omits slot numbers and exposes other hands and every library as counts only, so a `Policy` cannot read a hidden card.

## View modes: masked and clairvoyant

The engine always holds full state and has no clairvoyant flag; the view switch lives at the projection in `gx-encode` and the trait in `gx-policy`.

- **Masked (`--view=masked`, default):** a `Policy` reads `&SeatView`, hiding opponents' hands, every library and face-down cards the seat does not know.
- **Clairvoyant (`--view=clairvoyant`):** a cheating bot must implement the separate trait `ClairvoyantPolicy` over `&FullView` (every hidden zone filled), making full-information access visible in the function signature.
- **Runtime selection, never a Cargo feature:** drivers stamp `view=masked` or `view=clairvoyant` into every trace header and report.
- **Strict isolation:** parity runs are masked-only, `gx-server` refuses clairvoyant seats at live tables, and masked and clairvoyant results are never compared as equal (clairvoyant runs are only an upper bound, a training teacher or a rules diagnostic).

See [Encoders](hld/22-encoders.md#masked-versus-clairvoyant-views) for the exact `SeatView` and `FullView` zone layouts, compile-time checks and hidden-card permutation tests.

## Baselines

`gx-policy` ships one canonical copy of every baseline; measured instructions per decision live on [Policy cost](policy-cost.md).

<!-- main-table -->

| Name | Rule | `needs_chars` | Memory (bytes) | Cost class |
|---|---|---:|---:|---|
| `first` | Always pick index `0` (keep, pass priority, first option). | no | 0 | minimal (`SeatView` only) |
| `random` | Uniform draw over `0..p.codes.len()` via `draw` (`tag::RANDOM`). | no | 0 | minimal (`SeatView` + one `draw`) |
| `replay` | Play back a caller-owned answer slice (`0` past the end); not in the registry. | no | 16 | minimal (baseline for `Replay` differencing) |
| `fixed` | Keep; land precombat main; spell postcombat main; attack all; never block; 16-entry payment memory. | no | 84 | low (`SeatView` + linear option scan) |
| `fixed-commander` | `fixed` plus cast commanders in main and up to 4 non-mana activations in postcombat main. | no | 84 | low (`SeatView` + linear option scan) |
| `heuristic` | Mulligan to 2 to 5 lands; curve out by mana value; combat and target scoring; `tag::TIEBREAK`. | yes | 24 | moderate (pulls `chars`, scans board) |
| `hbot` | The default bot, an `Experimental` tier heuristic bot built stage by stage (land play, casts, abilities with no-op and redundant-crew skips, combat damage by rule, attacks, block plan, target cap, ties between players to the seat next in turn order), falling back to `heuristic`; [the how-to](bot-howto.md#the-example-berserk) wraps it. | yes | `size_of::<Memory>()` (432 at `1f5d0c29c`) | not measured on [Policy cost](policy-cost.md) (pulls `chars`, plans blocks) |
| `hbot-v1` | Same as `hbot`, except ties between players go to the lowest listed seat (`Hbot::v1`). | yes | same as `hbot` | not measured on [Policy cost](policy-cost.md) |
| `hbot-v3` | `hbot`, except that an ability is ranked by its whole cost and declined when it gives a card away for nothing, vehicles are crewed before combat only, the least useful object is sacrificed or discarded, and a creature type or colour is that of most of its creatures (`Hbot::v3`). | yes | same as `hbot` | not measured on [Policy cost](policy-cost.md) |
| `coverage` | `fixed-commander`, except that at a mode, an option or a "may" it sometimes takes another answer, so a run reaches more branches of a card; not a bot to win with. | no | not measured | not measured on [Policy cost](policy-cost.md) |

### Four `hbot` seats on the M1 lists

Four `hbot` seats on the four committed M1 lists, no stand-ins, automatic payment, cyclic orders (each list sits at every seat), seeds 1 to 200: 800 games, 800 ended, 0 loops, 0 stalls, 0 panics, 0 errors, 35.07 turns on average. Because every list plays every seat, the win share is the seat's, not a list's. Wilson 95% intervals; a fair seat is 0.25.

| Seat | Wins of 800 | Win share | 95% interval |
|---|---:|---:|---|
| 0 | 155 | 0.194 | 0.159 to 0.228 |
| 1 | 192 | 0.240 | 0.215 to 0.266 |
| 2 | 228 | 0.285 | 0.258 to 0.312 |
| 3 | 225 | 0.281 | 0.252 to 0.310 |

Measured at `5add89315` (release build) with card release `faces-oracle-20261126100203-s240-g0.20.1-r4`: `cargo run --release -p gx-bench --bin play -- runs/hbot-m1.toml`.

## Write your own

Implement `gx_policy::Policy` and hand your policy to any driver through `gx_policy::answer` (or `gx_policy::answer_with` when attaching an observability sink). Policies outside this repository implement the same trait against a pinned gaussian commit; [the how-to](bot-howto.md#track-b-a-bot-in-your-own-crate) shows how.

```rust
use gx_core::legal::{class, class_of};
use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx, Info, Policy, Tier, answer};

#[derive(Clone, Copy, Default)]
pub struct LandFirst;

static INFO: Info = Info {
    name: "land-first",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: 0,
};

impl Policy for LandFirst {
    fn info(&self) -> &'static Info { &INFO }
    fn reset(&mut self, _seed: u64, _seat: u8) {}
    fn choose(&mut self, _v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        p.codes.iter().position(|&c| class_of(c) == class::SPECIAL).unwrap_or(0) as u16
    }
}

// Driver loop:
// let idx = answer(&mut policy, &mut store, chars, &decision, codes, &cx);
```

The determinism rules (no carried generator, no allocation, clock or panic in `choose`, fixed-size `Clone` memory) are the rows of the table above; [the how-to](bot-howto.md) seats a bot and holds it to them.

## Policy versus driver

A policy never knows whether it is playing alone, in a ten-thousand-game batch, under Callgrind, inside a search rollout or at a server table. Because batching is a harness knob that changes independently of rules, `choose` takes no driver handle and the trait has no game-loop method.

| Runner need | How `Policy` gives it | Checked by |
|---|---|---|
| determinism | pure function of `(view, pending, ctx, memory)` plus `draw` | solo game equals game inside a batch |
| no hot-path allocation | fixed-size memory, no heap structures in `choose` | armed checking allocator per baseline |
| cheap forks | `Clone` memory of declared size, no generator state | `Info::memory_bytes` |
| attributable cost | driver brackets `answer`; Callgrind diffs against `Replay` | [Policy cost](policy-cost.md) |

## Parity runs

Four engines — gaussian, gorge, dirac and the third-party engine — play identical deals under one shared canonical vocabulary (`gx-oracle::canon` and `::trace`). Gaussian writes the shared `start.jsonl` deals, each adapter translates posed decisions into sorted `u64` canonical actions over deal ids, and `tools/xengine/parity/parity.py` compares the resulting traces offline.

![The parity loop: gaussian deals once, four engines play the same deals through one adapter vocabulary and one canonical policy, and the first line where two traces differ is classified.](img/policies-parity.svg)

No parity run yet. Once a parity run is published, this section renders four charts from `parity.json` and `results.json` (never committed):

- **Identical-game rate per pair (`xychart-beta` bar):** reads `pairs[pair].identical_rate` for each engine pair under `canon-fixed` and `canon-random`.
- **First-divergence classes per pair (stacked bar):** reads `pairs[pair].class_histogram` across the divergence classes below.
- **Canonical versus native decisions per game (grouped bar):** reads `per_engine[e].canonical_per_game`, `native_per_game` and `elided_per_game` (canonical counts match on identical games by construction; native counts show each engine's own decision grain).
- **Time and instructions per canonical decision:** reads validated perf rows from `results.json` (only rows whose rolling `trace_hash` equals the parity run's); gaussian's per-baseline policy overhead is on [Policy cost](policy-cost.md).

<details>
<summary>Full numbers: canonical decision, 7 rows</summary>

| Part | Summary (the code space and every question shape are in [Policies design](hld/26-policies.md#the-code-space)) |
|---|---|
| object ref (`u16`) | `0..=7` seats; `16 + seat*128 + pos` dealt cards; `0x4000 + n` created objects; `0xFFFF` none |
| action (`u64`) | `act:8 \| a:16 \| b:16 \| x:16 \| flags:8`, sorted ascending; choice index is the sorted position |
| decision (`D`) | `game`, `k`, `seat`, `kind`, `purpose`, `n`, FNV-1a 64 `options-hash`, `chosen`, `action` |
| grain rules | no mana abilities listed; auto-pay or canonical payment; single-option decision elision; one attacker/blocker at a time; CR 601.2 cast order; one trigger placement per decision |
| projection (`S`) | turn, turn step, seats, sorted public zones, sorted battlefield entries, top-down stack zone; FNV-1a 64 hash at each sync point |
| trace lines | `#` header (`view=masked`), `D`, `S`, `E` (rolling digest), `X` exceptions, `O`/`P` verbose extras, `B`/`U` bot-view lines |
| start file | JSON Lines per game with deck filenames and 0-based indices for commanders, hand and library (no card names) |

</details>

<details>
<summary>Full numbers: first-divergence classes, 12 rows</summary>

| Class | Seen as | Usually | Action |
|---|---|---|---|
| `start` | `S` at `k = 0` differs | adapter setup | fix the adapter |
| `unencodable` | `X ... unencodable` | adapter vocabulary gap | extend `canon` |
| `payment` | `S` differs only in tapped flags or pool | auto-pay source choice | canonical payment rule |
| `follow` | `X ... follow` at or before the difference | follower could not take the leader's `M` step | read the detail; triage |
| `botview` | `B` hash differs before `D` | adapter facts/declared bug, or `perm.*` rules diff | decode `U`; fix adapter or triage |
| `policy` | same `B` and `options-hash`, different `chosen` | bot copies disagree | golden vectors; `detail.repro` |
| `sequence` | different tag, `k`, `seat`, `kind` or `purpose` | grain or turn/trigger rule | triage |
| `options` | same decision, different `n` or `options-hash` | legality, timing, affordability | triage |
| `projection` | same decisions, `S` differs | resolution, triggers, SBA, combat | triage |
| `terminal` | `E` differs or trace ends early | loss or win rule (CR 104, 903.10a) | triage |
| `chance` | `X ... chance` before `k` | post-deal randomness | exclude; filter deck |
| `stall` | `X ... stall` | capacity or turn cap | count, never a pass |

</details>

## A bot every engine runs

Option-only canonical policies cannot inspect cards or permanents, while gaussian's native `heuristic` reads gaussian's `SeatView`, so neither plays sensibly on every engine. To run one sensible bot across engines, each participating adapter builds a shared **bot view** from its sync-point projection, the answering seat's hand, castable **card facts** from the run's facts file, current permanent facts and earlier declaration picks, and passes it to the **portable heuristic** (`canon-heuristic`). Today gaussian, gorge and dirac accept `canon-heuristic`; the third-party adapter accepts `canon-fixed` and `canon-random` and is skipped for `canon-heuristic` until it has a bot view. One Rust copy (`gx-oracle::canon`) and one Go copy (`xcanon`) stay pinned to shared golden files; see [Policies design](hld/26-policies.md#the-portable-heuristic) for the byte layout, rules and equality checks.

![A bot every engine runs: each adapter builds one bot view from its projection, hand, castable cards, permanents and declared picks, and the portable heuristic answers with an option index.](img/policies-botview.svg)

Worked examples from [`heuristic.tsv`](../tools/xengine/parity/golden/heuristic.tsv) (rows `H5`, `H8`, `H11` and `H14`, seed `0x2a`):

| Situation | Options (sorted) | Answer | Why |
|---|---|---|---|
| Own main phase, hand: 2-drop creature, 4-mana sorcery, commander (4) castable, 6-mana instant | pass, cast commander, cast creature, cast instant, cast sorcery | cast the commander | highest mana value that is not an instant; a tie goes to the lowest ref |
| Declare attackers, one 3/3; opponents at 30, 25, 25 with a 2/2 and a 1/1 | attack seat 1, 2, 3, no attack | attack seat 3 | lowest life, tie drawn from the game seed and the turn; nothing there survives and kills a 3/3 |
| Declare blockers, own 3/3; attackers 5/5 and 2/2 | block the 5/5, block the 2/2, no block | block the 2/2 | it survives and kills that one; against the 5/5 it would die for nothing |
| Declare blockers, own 3/3, the only attacker 2/2 has menace | block it, no block | no block | one blocker cannot block a menace attacker alone |

Gaussian's native `heuristic` remains frozen as gaussian's native yardstick; `canon-heuristic` is where new playing rules go.

## How a divergence becomes an issue

![Triage: a diverging trace line is judged against a CR id, never by majority; the verdict decides who gets the issue and gaussian's own repro uses invented stand-in cards.](img/policies-triage.svg)

Triage never uses majority vote. A rules-class divergence (`sequence`, `options`, `projection`, `terminal`) is diagnosed directly against a CR id:

- **gaussian wrong:** file a gaussian issue carrying the class, `k`, seed, start-file hash, canonical action prefix, differing projection fields, CR id and a failing `gx-scenario` repro with invented stand-in cards (no card names).
- **gorge or dirac wrong:** file a gorge ticket.
- **third-party engine wrong:** record in the untracked run report only.

## What it does not show

- **Rules coverage:** parity runs exercise only the cards in the shared deck set; see [Compliance](compliance.md) and [Line coverage](coverage.md) for rule-id and source-line coverage.
- **Bot playing strength:** `canon-fixed` and `canon-random` test rules agreement, not deck play quality.
- **Stack-heavy play:** the shared deck set favors creature and sorcery-speed lines over deep response stacks.
- **Chance after the deal:** phase-1 decks exclude cards that draw a random result after the opening deal; any game that still triggers one is marked `chance` and excluded from the identical-game denominator.

## Full numbers

<details>
<summary>Full numbers: per-engine parity rows, 4 rows</summary>

Populated from `parity.json` and `results.json` at publish time (no measured numbers are committed):

| Engine | Policy | Canonical decisions/game | Native decisions/game | Elided/game | us/canonical decision | Instructions/canonical decision |
|---|---|---:|---:|---:|---:|---:|
| gaussian | `canon-fixed` | No parity run yet | No parity run yet | No parity run yet | No parity run yet | No parity run yet |
| gorge | `canon-fixed` | No parity run yet | No parity run yet | No parity run yet | No parity run yet | No parity run yet |
| dirac | `canon-fixed` | No parity run yet | No parity run yet | No parity run yet | No parity run yet | No parity run yet |
| third-party engine | `canon-fixed` | No parity run yet | No parity run yet | No parity run yet | No parity run yet | No parity run yet |

</details>
