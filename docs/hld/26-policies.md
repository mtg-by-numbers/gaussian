# Policies: bots, drivers and cross-engine parity

A **policy** is one Rust trait (`gx_policy::Policy`) that answers a single decision for one seat from what that seat may know. A **driver** owns stores, stepping, seeds, forks, batching and counts; it calls the policy and never hands it a store handle. Cross-engine **parity runs** translate each engine's decisions into a shared canonical vocabulary so four engines play the same deals and report the first place they disagree.

![overview](img/26-overview.svg)

Terms: [glossary](../glossary.md). Where this page disagrees with [D1 to D31](00-decisions.md), the decision wins. The reader guide and consolidated hub is [Bots and policies](../policies.md).

## Rules designed here

None. This page homes no rule id. What a seat may know is CR 400.2 and 708.5, designed in [12](12-state-blob.md) ("Redact") and computed by `gx-view::seat_view`; the answering seat is CR 724.5, designed in [04](04-control-stack.md). The canonical-decision contract cites the rules an adapter must keep: CR 601.2 (the order of a cast's choices), CR 118.12 (unless costs), CR 701.24a (shuffle), CR 510.1c and 601.2d (division).

## What a policy is

A bot implements `gx_policy::Policy` ([`crates/gx-policy/src/lib.rs`](../../crates/gx-policy/src/lib.rs)):

```rust
pub struct Ctx {
    pub seed: u64,
    pub seat: u8,
    pub ordinal: u32,
    pub turn: u32,
}

pub enum Tier { Baseline, Experimental }

pub struct Info {
    pub name: &'static str,
    pub tier: Tier,
    pub needs_autopay: bool,
    pub needs_chars: bool,
    pub memory_bytes: u16,
}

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

![What a policy is](img/26-what-a-policy-is.svg)

- **Input.** `choose` receives only the answering seat's `SeatView` (CR 724.5: `Pending::answerer`), the `Pending` decision (its kind, topic, posing frame and legal action codes in canonical legal order), and the driver-filled `Ctx`. A policy that reads derived numbers (power, toughness, types, mana value) sets `Info::needs_chars`; the driver pulls `gx_view::chars` before constructing the view and charges that pull to the policy.
- **Output.** One `u16` index into `p.codes`, clamped below `d.count` by `gx_policy::answer`. Because combat declarations are posed one creature at a time ([D16](00-decisions.md)), no multi-answer intent type is needed at the policy seam.
- **Randomness as `draw`.** Game randomness belongs to the driver's `ChanceSource` ([03](03-events-journal.md)). Policy randomness comes only from `gx_policy::draw(cx, salt, bound)`, a pure function of `(game seed, seat, decision ordinal, domain-separation tag)` with zero carried state; see [Seeding](../seeding.md) for the SplitMix64 contract, tag table and golden vectors.
- **Forced decisions.** `forced(kind)` is offered a decision with exactly one legal action, without a view. `true` means the policy has updated its memory exactly as `choose` would have there, and the driver answers 0 (the only index the clamp can return) without building a view or calling `choose`; the default `false` asks as usual. The driver still makes the `chars` pull `Info::needs_chars` asks for. `heuristic` and `hbot` take a priority decision whose only action is the pass (CR 117.3d); the search walk and settle use it, which removes most of their asks ([policies](../policies.md)).
- **Per-game memory.** A policy may keep fixed-size memory cleared by `reset(seed, seat)` and declared in `Info::memory_bytes`. `Policy` stays object safe (`dyn Policy`), while every in-tree baseline derives `Clone` so forking drivers bound `P: Policy + Clone`.
- **Hidden information by type.** `SeatView` keeps its `Board` private, never exposes a slot number, and refuses another seat's decision (`NotAnswerer`). A **clairvoyant policy** that inspects every hidden zone must implement the separate trait `ClairvoyantPolicy` over `gx_encode::FullView` (`gx_policy::answer_clairvoyant`). Drivers pick the **view mode** at run time (`ViewMode`: `--view=masked` default, or `--view=clairvoyant`), never via a Cargo feature; parity runs are masked-only, and `gx-server` refuses clairvoyant seats at live tables. See [22 encoders](22-encoders.md#masked-versus-clairvoyant-views) for the exact layouts and compile-time and permutation proofs.
- **Observability and registry.** `gx_policy::answer_with` reports each decision and optional `obs::Note` to a generic `obs::Sink` whose `NoSink` (`ON = false`) compiles out completely. `gx_policy::registry` exposes every registered baseline as the value enum `Baseline` (no `Box<dyn Policy>` allocation) through `names()`, `baseline(name)` and `info(name)`; `gx_policy::Policies` is the same names as a value (`builtin()`, `register(make)`, `make(name)`) so a bot defined outside the tree registers by name without an edit to the crate.

## Policy and driver

A policy answers one decision; a driver owns every outer resource. Keeping every boundary item in one table prevents a policy from coupling to a host's loop or memory layout.

<details>
<summary>Full numbers: policy and driver boundary, 9 rows</summary>

| Trait or item | Crate | Owns | Called by |
|---|---|---|---|
| `step`, `apply` | `gx-core::control` | transitions and the legal list | drivers |
| `ChanceSource`, `Picker` | `gx-state::rng` | the game's random results | the engine, from the driver's source |
| `Journal`, `UndoTarget`, `MarkOps` | `gx-state::journal` | undo marks and forks | drivers, search |
| `Engine` (`setup`, `tape`, `apply`, `observe`) | `gx-scenario::run` | a scripted game | the scenario runner |
| bench workloads, `RealWorld` | `gx-bench` (protected) | counted workloads | `tools/bench/run.py` |
| `SeatEncoder`, `FullView` | `gx-encode` | seat projection and net input rows | policies, evaluators |
| `Evaluator` (stub), `NetHeader` | `gx-infer` | leaf values and encoder resolution | search |
| `Policy`, `ClairvoyantPolicy`, `answer` | `gx-policy` | one decision answer | every driver |
| `CanonPolicy`, trace format | `gx-oracle::canon`, `::trace` | parity answers and trace records | parity adapters |

</details>

**Why a policy never sees batching.** Batching (process pinning, forks, shards, undo marks) is a harness setting that changes with the runner. If a policy could observe batching, its answers could drift between a solo game, a batch run, Callgrind, a search rollout and a wire session, breaking both parity traces and cost attribution.

| Runner need | How the trait gives it | Checked by |
|---|---|---|
| determinism | pure in `(view, pending, ctx, memory)`; `draw` only | `gx-policy` test: solo game matches game inside a batch; `gx_run::botkit::check` (alone equals series, replay equals) |
| no allocation on the hot path | fixed-size memory, no `Vec` in `choose` | armed-allocator test (`gx_alloc::check::arm()`) per baseline; `gx_run::botkit::check` (no allocation, index in range) |
| cheap forks | `Clone` memory of declared `memory_bytes`, no RNG state | `Info::memory_bytes` and `Clone` bounds |
| attributable cost | driver brackets `answer`; Callgrind diffs a policy game against `Replay` of its recorded answers | `tools/bench/policy_cost.py` ([Policy cost](../policy-cost.md)) |

`gx-policy` is a public edge crate (`std`, signed-off allocation only outside `choose`). Policies outside this repository (such as learned nets or persona bots) implement `gx_policy::Policy` against a pinned gaussian commit.

## Baselines

The baseline policies live once in `gx-policy` so server seats, drivers and cost measurements share one copy. `gx-server` seats any registered baseline in process as `native-<name>` (`gx_server::bot::Policy::Native`) and pins `native-fixed` equal to the wire-protocol bot by event-chain hash; the protected bench's own copy in `crates/gx-bench/src/real_game.rs` stays untouched so its counts stay pinned.

<!-- main-table -->

| Name | Registry | `needs_autopay` | `needs_chars` | Memory (bytes) | Decision rules |
|---|---|---:|---:|---:|---|
| `first` | yes | yes | no | 0 | Always index `0`: keep, pass priority, first listed option. |
| `random` | yes | yes | no | 0 | Uniform over `0..p.codes.len()` via `draw` under `tag::RANDOM`. |
| `replay` | no | no | no | 16 | Returns answers from a caller-owned slice in order; `0` past the end with `ran_out()`. |
| `fixed` | yes | no | no | 84 | Wire-bot rules: keep; first land in precombat main; first spell in postcombat main; attack all; never block; topic-blind `Choose` with 16-entry mana-payment memory and abandon-turn guard. |
| `fixed-commander` | yes | no | no | 84 | `fixed` plus Commander extras: cast from the command zone in main; activate up to 4 non-mana abilities per turn in postcombat main. |
| `coverage` | yes | no | no | 92 | For soak and ledger runs, not play strength: `fixed-commander`, but at a mode, an X, a kicker or gift or a "may" (`Announce` and `YesNo` topics, two or more codes) one decision in two takes another code, drawn by `draw` under `tag::COVERAGE`, so a run reaches every branch of a card; in precombat main it also activates a listed ability one decision in two (at most 2 a turn), so a vehicle crewed there attacks, and it picks a permanent or card (a casualty or gift sacrifice, a discard) by the draw, not the first listed. A `[[seat]] policy = "coverage"` in a run file takes it. |
| `heuristic` | yes | yes | yes | 24 | Keep 2 to 5 lands (mulligan once); play lands; sorceries precombat, non-instants postcombat, instants at opponents' end steps by highest mana value; safe/lethal attacks at the lowest-index seat tied at the lowest life, profitable/chump blocks, target selection, `tag::TIEBREAK` tie-breaker (targets only). |
| `hbot` | yes | yes | yes | `size_of::<Memory>()` | Default bot: a staged heuristic bot (land play, casts, abilities skipping provable no-ops and already-crewed vehicles, crew with fewest creatures, combat damage by rule, attacks, full block plan, target repeat cap, player ties to the seat next in turn order); falls back to `heuristic`. |
| `hbot-v1` | yes | yes | yes | `size_of::<Memory>()` | Same as `hbot`, except ties between players go to the lowest listed seat. |
| `hbot-v3` | yes | yes | yes | `size_of::<Memory>()` | `hbot` plus: an ability's rank counts life, energy, counters and objects, none gives a card away for nothing, crew only before combat, the least missed object pays, a creature type or colour is the most common among its own known creatures. |

## Watched games

A bot once repeated one undone action until the decision cap for weeks, and a training run found it, not a check. So every whole game a runner plays is watched (`gx_policy::watch`), and every run prints one line of counts (`pair: watched: ...`, `play: watched: ...`):

- **Undone**: a seat takes an action at a priority decision, and the game's next priority decision is that seat's again at the same position: the engine took the action back (CR 734.1). Under automatic payment nobody chose that, so it is a finding ([05](05-cast-resolve.md), "no dead end").
- **Repeat**: how often one answer was given at one position in one turn, counted once between two priority decisions. A third time is a finding: a player stops a loop made of its own optional choices (CR 732.2a, 104.4b).
- **No answer**: a decision posed with an empty list.

The position is what the answering seat sees (`repeat::state_key`) and the step. It does not see a library's order, a shield or a "once each turn" mark, so an action that changes only those counts as no change.

`crates/gx-run/tests/watched_games.rs` plays a small fixed set of two-player games with decks built to make payment go wrong, and holds every finding to a list of known ones that may only shrink. A failure prints the board, the decision and the answers. `GX_WATCH_GAMES=N` plays N games of each table by hand.

`hbot` takes an optional choice, but not twice at one position in one turn with a priority decision between: its yes led back to the question, and only its own no ends such a loop.

A search seat keeps its turn history for the whole game: a driver that builds a searcher per decision passes it on (`Searcher::guarded_by`, `Searcher::history`).

## Canonical decisions

[D22](00-decisions.md) defines engine-neutral **intents** between L0 sync points, checked by full [12](12-state-blob.md) state-blob hashes. Until every reference engine has a blob exporter and a live harness, phase-1 parity runs refine D22 in `gx-oracle::canon` and `gx-oracle::trace` (both `core`-only files so standalone adapters can compile them directly).

![Canonical decisions](img/26-canonical-decisions.svg)

Instead of translating compound intents live, gaussian deals once into a shared JSON Lines start file (`--start-out`), every engine adapter translates each posed decision into a sorted list of `u64` **canonical actions** naming objects by **deal id**, and one pure `CanonPolicy` (`canon-fixed` or `canon-random`) picks an index. Because the policy depends only on what each `D` record captures, offline trace comparison (`tools/xengine/parity/parity.py`) stops at the exact line where a live lockstep run would stop, and the **sync-point projection hash** (`S`) stands in for 12's blob hash.

Two engines play the same deal in lockstep only if they pose every decision in the same words. This section is that wording: the codes every adapter writes, the order of options, what a parity run compares, and how a difference between two engines is classified before anyone writes code. Conformance fixtures pin it, and both adapters must pass them. The byte-level reference is the module docs of [`gx_oracle::canon`](../../crates/gx-oracle/src/canon.rs) and [`gx_oracle::trace`](../../crates/gx-oracle/src/trace.rs); this section says what those codes mean between engines and how they change. gaussian leads a lockstep run; gorge follows it decision by decision. The encoding of the seat's own view is the other half, in [22 encoders](22-encoders.md#built-today-the-rows1-layout).

`canon-random` draws uniformly over the sorted options, with one limit: a seat never draws the same `ACTIVATE` ability (same source and ordinal) a ninth time in one turn while another option is listed (`CANON_RANDOM_ACTIVATION_CAP` = 8, the count resets each turn and at `reset`). CR 602.1 sets no limit on activations; this is a policy limit only, so a free repeatable ability cannot keep a game running to an engine's decision cap (#5996). The Go port (`xcanon`) is not changed yet.

![The canon contract](img/26-canon-overview.svg)

### Classify every difference first

Every difference a parity run finds gets exactly one of three classes before any change is made. The class decides where the fix goes.

| Class | What it is | Where the fix goes | Never |
|---|---|---|---|
| **question shape** | Both engines offer the same legal choices but ask in different words: one poses a "you may pay" as YES / NO, the other as two modes; one lists "up to N targets" with a stop action, the other with none. | Both adapters normalise to one canonical form, written here and pinned by a fixture row. | Change an engine to match another engine's wording. |
| **capability gap** | One engine, or its driver, cannot reach a legal action in the mode tested: the gorge follower's planner never offers a kicked cast, so the leader's kicked cast has no counterpart. | The driver that lacks the action gains it. Until then the run gates the action off for both sides and counts it. | Hide the action in an adapter (answering the question for the policy, dropping an option), except as a named, gated stopgap listed under "Named gaps". |
| **rules disagreement** | The engines offer different legal choices for the same state. | The wrong engine, with the CR rule and corroborating Forge, XMage or ruling evidence in the commit. | Fix the engine that leads only because it leads, or revert a cited fix because the other engine diverges. |

A difference is a question shape only when the decode back to the engine's own answer is a bijection: every canonical option answers exactly one native option, and no option is invented or dropped. Anything that adds, drops or answers an option is a capability gap or a rules disagreement.

<details>
<summary>Full numbers: how the classes landed in the 12-05 and 12-06 runs, 11 rows</summary>

| Finding | Class | Fix |
|---|---|---|
| "Up to N" targets: the stop action had no code on the gaussian side | question shape | `DONE` in the target decision (#2560) |
| Choose a colour; a modal trigger's mode; an activated ability's X | question shape | `MODE 0..4` W U B R G; `MODE` per mode; `NUMBER` per amount (#2560) |
| A post-deal library shuffle | question shape (side data) | the leader writes `R`; the follower replays it (#2566) |
| "You may pay" in a resolving spell: YES / NO against two modes | question shape | `MODE 0` pays, `MODE 1` declines (#2568) |
| A kicked cast: gaussian asks after the cast, gorge lists it as a cast | question shape | `CAST` with `FLAG_KICKED` beside the plain `CAST` (#2583) |
| The gorge follower never offers a kicked cast | capability gap | the follower plans the kicked cast; gated off until then (gap G4) |
| An additional cost with an unaffordable branch; a target-dependent cost reduction | rules disagreement (open) | per card, CR 601.2b, 601.2f; corroborate before either engine changes (#2567) |
| A land or rock that adds one mana of the colour it chose: gaussian's canonical plan never took it, so it paid with a higher-keyed source | capability gap | the gaussian adapter reads the chosen colour into the candidate (`canon_mana_chosen.rs`, CR 607.2, 106.1) |
| A `{T}`, sacrifice-this source: the follower took it before a creature that pays alone | capability gap | the follower's plan admits such a source only in a second pass, as grain rule 2 says (`paymin.go`, CR 605.1a, 601.2g) |
| A land that adds one of two colours, floated for a shape or flash-for-a-surcharge cast: the follower's probe saw no mana (gorge asks the colour after the activation), so it skipped the land | capability gap | the follower probes each colour of that ask and answers it with the planned colour, unposed (`canon_floatpick.go`, grain rule 1) |
| Several attackers dividing combat damage: the follower posed them in gorge's queue order | capability gap | the follower looks ahead on a clone and poses the divisions in ascending attacker ref, as canon.rs says (`canon_divorder.go`, CR 510.1) |

</details>

### The code space

A decision is one record: the seat that answers, a **kind**, a **purpose**, and its options as sorted `u64` canonical actions. The policy answers with the index of its pick in that sorted list.

```text
action:  63..56   55..40   39..24   23..8    7..4         3..0
         act:8  | a:16   | b:16   | x:16   | bits:4     | owner:4
```

| Field | Meaning |
|---|---|
| ref (`a`, `b`) | `0..=7` a seat; `16 + seat*128 + pos` a dealt card (commanders, hand, library top first, as the start file lists them); `0x4000 + n` the n-th object created in play; `0xFFFF` none |
| `x` | an ordinal: a face or alternative cost (`CAST`), an ability (`ACTIVATE`), a special action (`SPECIAL`), an occurrence (`ORDER`), a mode, a number |
| owner (flags bits 0..3) | `seat + 1` of the object in `a` (in `b` for `TARGET`, `ATTACK`, `ASSIGN`); `0` when that operand is a seat or absent, and always `0` for `NO_ATTACK` |
| flags bit 4 | `FLAG_KICKED` (`0x10`) on a `CAST` that pays its one kicker (#2583); no other act carries it |
| purpose | `pack(CAST or ACTIVATE, object, 0, 0, owner)` while a cast or activation is announced; `pack(ORDER, source, 0, 0, owner)` for a trigger's targets and modes; `0` otherwise (canon.rs grain rule 10) |

<details>
<summary>Full numbers: canonical actions, 26 rows</summary>

| Act | Byte | Operands | Posed in |
|---|---|---|---|
| `PASS` | `0x00` | none | `PRIORITY` |
| `KEEP` | `0x01` | none | `MULLIGAN` |
| `MULLIGAN` | `0x02` | none | `MULLIGAN` |
| `PLAY_LAND` | `0x10` | `a` card | `PRIORITY` |
| `SPECIAL` | `0x11` | `a` object, `x` special-action ordinal (`0` turn face up, `1` plot, `2` foretell) | `PRIORITY` |
| `CAST` | `0x30` | `a` card, `x` face or alternative cost; flags bit 4 kicked | `PRIORITY` |
| `ACTIVATE` | `0x40` | `a` source, `x` printed ability ordinal, never a mana ability | `PRIORITY` |
| `ORDER` | `0x60` | `a` trigger source, `x` occurrence among the options offered | `ORDER` |
| `ATTACK` | `0x70` | `a` creature, `b` defender (owner of `b` when it is a permanent) | `ATTACK` |
| `NO_ATTACK` | `0x71` | `a` creature, owner always `0` | `ATTACK` |
| `BLOCK` | `0x80` | `a` blocker, `b` attacker | `BLOCK` |
| `NO_BLOCK` | `0x81` | retired: blocks are one pick list of `BLOCK` pairs and `DONE` (`0xF0`) | `BLOCK` |
| `TARGET` | `0x90` | `b` target | `CHOOSE` |
| `MODE` | `0x91` | `x` mode ordinal | `CHOOSE` |
| `NUMBER` | `0x92` | `x` the number | `CHOOSE` |
| `YES` | `0xA0` | none | `CHOOSE` |
| `NO` | `0xA1` | none | `CHOOSE` |
| `PICK` | `0xB0` | `a` card | `CHOOSE` |
| `TOP` | `0xC0` | `a` card stays on top | `ARRANGE` phase one |
| `BOTTOM` | `0xC1` | `a` card to its library's bottom | `ARRANGE` phase one |
| `GRAVEYARD` | `0xC2` | `a` card to its graveyard | `ARRANGE` phase one |
| `NEXT_ON_TOP` | `0xC3` | `a` next card of the kept order | `ARRANGE` phase two |
| `ASSIGN` | `0xC4` | `b` recipient of one point | `DIVISION` |
| `PAY` | `0xC5` | none | `UNLESS` |
| `DECLINE` | `0xC6` | none | `UNLESS` |
| `REPLACE` | `0xC7` | `a` the effect's source, `b` the affected object or player | `REPLACE` |
| `DONE` | `0xF0` | none: stop picking or decline optional replacements | `CHOOSE`, `BLOCK`, `REPLACE` |

</details>

The kinds, by byte: `PRIORITY` 0, `MULLIGAN` 1, `ATTACK` 2 (one creature per decision, ascending ref, grain rule 4), `BLOCK` 3 (one pick list of legal `BLOCK` pairs and `DONE`, grain rule 4), `CHOOSE` 4 (one pick; `DONE` once the minimum is met), `ORDER` 5 (one trigger placement), `ARRANGE` 6, `DIVISION` 7 (one point of damage), `UNLESS` 8 and `REPLACE` 9 (one replacement effect applied, CR 616.1; [12](12-state-blob.md) X12).

### Refs, sequences and the projection

Every object is named by a `u16` ref from the shared start file, never by a store slot or a card name: the ref ranges are the `a` and `b` row above, and the sort order of a decision's options is the order of the packed `u64`. An options hash is FNV-1a 64 over the sorted actions' little-endian bytes, and the policy answers with the index into that sorted list (`CanonPolicy::pick`).

Three kinds are a sequence of small decisions, never one large option list. `ARRANGE` (CR 701.22 scry, CR 701.25 surveil) is a destination per card in ascending ref order (`TOP`, `BOTTOM` or `GRAVEYARD`, a destination the ask's bounds force being elided), then a `NEXT_ON_TOP` per kept position, the last elided. `DIVISION` (CR 601.2d, CR 510.1c) is one `ASSIGN` per point of damage, the recipient in `b`, its owner in the flags; combat damage has no floor, and a total divided among targets gives each target one point first. `UNLESS` (CR 118.12) is the election `PAY` or `DECLINE`; the payment a `PAY` leads to is the ordinary payment decisions. `cargo test -p gx-oracle --test tests canon_kinds::` pins the bytes.

At each sync point the projection (`S`) hashes, in little-endian bytes with a `u16` count before every list, the turn, step, active and priority seats, each seat's life, lost, poison, hand and library counts, commander tax and commander damage, the sorted graveyard, exile and command refs, the sorted battlefield entries (`BattlefieldEntry::BYTE_LEN` bytes each) and the top-down stack refs. The projection stands in for [12](12-state-blob.md)'s blob hash. Golden vectors, `policy.tsv` and `projection.tsv` under [`tools/xengine/parity/golden/`](../../tools/xengine/parity/golden/policy.tsv), pin the Rust and Go copies; `cargo test -p gx-oracle --test tests canon_golden::` reads them, and the worked trace they pin is in [22](22-encoders.md#worked-example-one-priority-decision).

### Question shapes

Each row is one normalisation: the native question each engine asks, and the one canonical form both adapters write. A row here has a fixture row in `decisions.tsv` (its id in the last column).

<details>
<summary>Full numbers: question shapes and their canonical forms, 24 rows</summary>

| Question | gaussian asks | gorge asks | Canonical form | Fixture |
|---|---|---|---|---|
| up to N targets | targets plus the stop action | a target pick list with `Min` 0 | `TARGET` per target plus `DONE` | `target-up-to` |
| choose a colour | `CHOOSE` 0..4 | `color` options | `MODE 0..4`, W U B R G | `choose-colour` |
| choose a creature type (CR 205.3m, 614.1c, 608.2d) | a `TYPE` choose over every creature type of the program | `type` options, game-state order | `MODE` x = place in `creature_types.tsv` (G1) | `choose-creature-type` |
| a modal trigger's mode (CR 603.3c, 700.2a) | an announce of the mode | a `modes` ask | `MODE` per mode index | `trigger-mode` |
| a mode already chosen or without a legal target is withheld (CR 700.2, 700.2a) | the printed mode index | a `modes` ask numbered over the eligible modes | `MODE` with the printed index; gorge maps through the ask's eligible list | `trigger-mode-not-chosen-yet` |
| an activated ability's or a spell's X (CR 107.3a) | an announce of the amount | `x` options | `NUMBER` per amount | `activation-x`, `cast-x` |
| "you may" in a trigger | YES / NO | a `trigger_optional` ask | `YES` / `NO` | `you-may-trigger` |
| an ability's "you may pay" | a `PAY` choose | `trigger_cost_pay` / `trigger_cost_decline` | `YES` / `NO` | `trigger-cost-pay` |
| a resolving spell's "you may pay" | a `PAY` choose, no `UNLESS` bit | an `unless_pay` modes ask | `MODE 0` pays, `MODE 1` declines | `spell-pay-as-mode` |
| "unless you pay" (CR 118.12) | a `PAY` choose with the `UNLESS` bit | `unless` / `ordinary` | `UNLESS`: `PAY` / `DECLINE`, purpose 0 | `unless` |
| ward (CR 702.21a) | a `PAY` choose with the `UNLESS` bit | an `unless_pay` modes ask with no source | `UNLESS`: `PAY` / `DECLINE`, purpose 0 | `ward-unless` |
| an ability's "unless they pay" (CR 118.12), e.g. "loses 5 life unless they discard a card" | a `PAY` choose with the `UNLESS` bit | an `unless_pay` modes ask naming its source, its ability not switched (no `UnlessSwitched$`) | `UNLESS`: `PAY` / `DECLINE`, purpose 0; a switched ask ("you may pay; if you do") stays the `MODE 0` / `1` pair | `unless-ordinary-ability` |
| a cast from another zone by permission (CR 601.3, 702.34a) | a cast whose mode is flashback, a graveyard, exile or library-top permission | a cast with no alternative cost | `CAST` with `x` = face, never the permission | `priority-permission-casts` |
| which replacement effect applies next (CR 616.1, 614.1, 702.52a) | a replacement choose, one code per candidate entry plus declines for optional ones | a `replacement` ask, one option per effect's source | `REPLACE` per effect: source in `a`, affected in `b`, plus `DONE` when every applicable effect is optional (a lone optional is `REPLACE` / `DONE`), purpose 0 | `replace-order` |
| commander to the command zone (CR 903.9a) | a state-based or replacement YES / NO | `command_zone` / `leave` | `YES` / `NO` | `commander-zone` |
| choose cards (discard, search, sacrifice) | object picks | a pick list | `PICK` per card, `DONE` once the minimum is met | `discard-pick`, `search-up-to` |
| crew or saddle cost (CR 702.122a, 702.171a, 601.2h) | object picks over the untapped creatures, delivered whole | a tap-for-power request, one pick per card | `PICK` per creature of positive power, `DONE` once their powers total the cost; asked nothing while every such creature is needed | `crew-pick-then-done` |
| "you may" or "unless you" over one object you sacrifice, discard or tap (CR 608.2d, 118.12, 701.21a, 701.9a) | object picks, then `DONE` to decline | one pick list; the glue poses no `YES` / `NO` or `PAY` / `DECLINE` first | `PICK` per candidate, `DONE` declines, purpose 0; no candidate is asked nothing; `YES` / `NO` and `PAY` / `DECLINE` stay where no object is chosen (a mana or life payment) | `optional-object-pick` |
| collect evidence N (CR 701.59a) | object picks from the graveyard | a pick list of its own request kind | `PICK` per card, `DONE` once their mana values total N | `discard-pick` |
| a choice of one of two piles another player separated (CR 700.3) | YES / NO, `YES` the pile the separator made | a two-pile modes ask, the separator's pile first | `CHOOSE`: `YES` / `NO`, purpose 0 | none |
| scry, surveil | one arrange ask | one arrange ask with piles | `ARRANGE`: destinations, then the kept order | `arrange-*` |
| divide damage | an amount per recipient | one option per split | `DIVISION`: one `ASSIGN` per point above the floor | `division-*` |
| a cast as though it had flash for an extra cost (CR 702.8a, 601.2f) | the plain cast, listed at instant timing at the raised cost | a cast option of mode `mayflash`, which only the potential-cast walk prices | the plain `CAST` (`x` = face); off sorcery timing it is the only cast of the card, in a main phase the plain cast covers it | `priority-mayflash-cast` |
| choose cards from a hidden or public zone by an effect (a return from the graveyard, a hidden-origin pick) | object picks | a `hidden_pick` list | `PICK` per card, `DONE` once the minimum is met | `hidden-pick` |
| kicker (CR 601.2b, 702.33a) | YES / NO after the spell is chosen | a second cast option | a second `CAST` with `FLAG_KICKED` | `priority-kicked-cast` |
| turn face up, plot, foretell (CR 116.2b, 116.2h, 116.2k) | `TurnFaceUp`, `Plot`, `Foretell` priority actions | special priority action | `SPECIAL` with object in `a`, ordinal in `x` (`0` turn face up, `1` plot, `2` foretell) | `priority-special` |
| hybrid or Phyrexian split (CR 107.4e, 107.4f) | an announce | settled by the payment | not posed: the payment settles it (gap G2) | none |

</details>

### Option ordering

The options of one decision are sorted ascending as `u64`; the policy's answer is an index into that list. Two consequences follow, and both adapters enforce them.

- **No two options share a code.** An adapter that would write the same code twice stops the game `X unencodable`; the duplicate is a question shape to resolve here (a new operand), never a tie to break.
- **A one-option decision is elided** (grain rule 3) and counted in `E`. A fixture row always has two or more options.
- **So is a pick every candidate of which must be taken** (grain rule 3): "each player sacrifices thirteen creatures" with two on the battlefield has one outcome. gorge's engine asks nothing there; gaussian's asks one pick at a time, and its adapter answers each pick whose remaining minimum covers every candidate itself (no `DONE` listed), counted in `E`. No fixture row: there is no canonical decision.

Within one decision, the order therefore follows the code: act first, then `a`, then `b`, then `x`. Codes that list several values of one question (`MODE`, `NUMBER`, `ORDER` occurrences) must use the same ordinal space on both sides, which is why a value list whose order depends on game state (a creature type) is mapped to a fixed list first (G1).

### What a run compares

![What a run compares](img/26-what-a-run-compares.svg)

A parity run compares the **pair stream** of each game: its `D`, `S`, `B`, `E` and `X` records in file order. Everything else is **side data**: read by game and record index, never part of the stream, never in the rolling digest (`D`, `S` and `E` only). The record grammar is [`trace.rs`](../../crates/gx-oracle/src/trace.rs); the classes are [`parity.py`](../../tools/xengine/parity/parity.py)'s.

| Record | Role | Stream |
|---|---|---|
| `D` decision, `S` projection hash, `E` game end | the decisions and the state at each sync point | compared, digested |
| `B` bot view hash, `X` exception | the bot's input; a stop and its class | compared |
| `M` payment, `R` shuffle | what the leader did that the follower replays (partner B's adapter writes `M` under `--trace-verbose` too: `game_labels.py` prints the first payment made from other sources) | side data |
| `G` object given up | an object a mana ability took as its cost in a payment (`G g k seat source object`), chosen by grain rule 2 and posed to nobody; `parity.py` reports their number per side as `silent` | side data |
| `O` options, `P` projection bytes, `U` view bytes | verbose detail that names a difference | side data |

An `N` record (`N g k turn seat act source x kicked found`) is a play an adapter left out of its option list because the payment rule finds no plan for it. `found` is 1 where a copy of that engine's game found a payment. It is 0 where none was found, which does not show that the play cannot be paid. `parity.py` counts both (`left-out-payable`); they are side data.

A `J` record (`J g k issue seat source`) is one use of an adapter's workaround for a fault of its engine's own card data. `parity.py` reports the uses as `worked_round`, and `game_labels.py` prints a line per game and the count; they are side data.

An `R` record (`R g k seat len perm [refs [b|c]]`, or `R g k seat len bits f` for coin flips) is one library shuffle the leader made after the deal: `perm[k]` is the old position of the card now at `k` (CR 701.24a), and `refs[j]`, when present, is the ref of the card the leader held at old position `j`. An engine may leave a searched card in place or set it aside before the shuffle (CR 701.23a moves nothing), so the follower applies `perm` to the leader's order, found by ref, and not to its own. It relabels its refs by library position, because gaussian's refs follow slots and a shuffle moves cards between slots ([`canon_chance.rs`](../../crates/gx-bench/examples/xengine/canon_chance.rs), [`canon_chance.go`](../../tools/xengine/gorge-side/files/cmd/enginebench/canon_chance.go)). A trailing `b` marks a library effect that puts cards on the bottom in a random order (CR 401.4) instead: `refs` are its cards in the order the effect began with (top first) and `perm[j]` is the place there of the card now `j`th; the follower answers gorge's Fisher-Yates draws for that effect with the places that reach the order, and declines every other draw.

In a lockstep run (`--shuffles`) gaussian also takes partner B's bottom order, where its own effect puts the same cards there at random. Partner B does not tell whether an order was random, so its glue writes a `b` record for every answer that put two or more cards on the bottom, and writes a changed library of at most 12 cards whole; without a record for a whole library that small, it lies as before. A match therefore does not show that both engines asked for a random order. Once gaussian has taken an order, its own `b` record has the end order right, but its `refs` are no longer the order the effect began with, because the refs moved with the cards. A trailing `c` marks the cards an answer moved from the seat's hand to its graveyard, `refs` in the order they went there and `perm` the places 0 to `len - 1`. gaussian takes the first of them that is in the hand where it discards a card at random itself (CR 701.9b), and runs the step again with the partner's result where a step draws from a library it has just shuffled. A trailing `f` (with `len` comma-separated bits in place of `perm` and no `refs` field) marks one or more coin flips (CR 705.1, 705.2): `0` for heads / won (matching gaussian's `FLIP` draw value) and `1` for tails / lost. Under `--shuffles`, gaussian answers its own `FLIP` draws before decision `k` from those bits in order when the seat matches, and leaves any unexplained flip as `X chance`.

<details>
<summary>Full numbers: exclusion reasons, 7 rows</summary>

A game is excluded (never a pass) when one of these sits at or before its first difference on either side.

| Exclusion | Meaning |
|---|---|
| `chance` | a random result after the deal other than a shared shuffle (gap G3) |
| `stall` | the turn limit was reached |
| `unencodable` | a decision has no canonical form yet: a question shape this page does not cover |
| `refused` | a deck holds a card one engine refuses |
| `error` | the driver failed |
| `panic` | a recovered driver panic, counted apart so a crash never reads as a gap |
| `missing` | one engine has no trace for the game |

A game-over sync point (a seat lost and at most one is left) compares turn, step, the active and priority seats (priority is the active seat: nobody holds it once the game is over, CR 104.2a) and the seats, not the object lists: one engine stops at the loss, the other applies the leaver's departure first (CR 800.4a), and no player decides either. `canon.rs` "Projection" states it.

Otherwise the first difference has one class: `start`, `sequence`, `options`, `policy`, `projection`, `botview`, `payment`, `follow`, `chars` or `terminal` (their meaning: the `parity.py` module docs).

</details>

### The first divergence

When two traces differ, `parity.py` names the **first divergence** and its class:

<details>
<summary>Full numbers: first-divergence classes, 12 rows</summary>

| Class | Seen as | Usually | Action |
|---|---|---|---|
| `start` | `S` at `k = 0` differs | adapter setup (deal, commander, life) | fix the adapter |
| `unencodable` | `X ... unencodable` line | adapter vocabulary gap (excluded from rate) | extend `canon` |
| `payment` | `S` differs only in tapped flags or mana pool | adapter auto-pay choice | apply canonical payment rule |
| `follow` | `X ... follow` at or before the difference | a follower could not take the leader's `M` step | read the detail (`not-offered`, `wrong-mana`, `cost`, `pool`, …) and triage |
| `botview` | `B` hash differs before `D` | adapter facts/declared bug, or derived `perm.*` rules diff | decode `U` fields; fix adapter or triage |
| `policy` | same `B` and `options-hash`, different `chosen` | bot copies disagree on identical input | check golden vectors; `detail.repro` |
| `sequence` | different record tag, `k`, `seat`, `kind` or `purpose` | grain mismatch or turn/trigger rule | triage |
| `options` | same decision, different `n` or `options-hash` | rules: legality, timing, affordability | triage |
| `projection` | same decisions, `S` hash differs | rules: resolution, triggers, SBA, combat | triage |
| `terminal` | `E` differs or one trace ends early | rules: loss or win conditions (CR 104, 903.10a) | triage |
| `chance` | `X ... chance` before `k` | post-deal randomness (excluded in phase 1) | count; filter deck |
| `stall` | `X ... stall` line | capacity or turn cap (excluded, never a pass) | count; diagnose stall |

</details>

Triage never uses majority vote. Every rules-class divergence (`sequence`, `options`, `projection`, `terminal`, or a `perm.*` `botview` diff) is checked against a CR id: a gaussian error becomes an issue with a failing `gx-scenario` repro using stand-in cards; a gorge or dirac error goes to a gorge ticket; a third-party engine error stays in the untracked run report.

A payment the seat can never make is not a vocabulary gap: when a mana window offers `DONE` with the abandon operand (CR 601.2g, 601.2h), or when the greedy fallback's answer comes back as the identical priority decision after the engine rolled the cast back (CR 732.1), the gaussian driver stops the game with `X ... unencodable mana plan unpayable` instead of re-answering it to the decision cap. The `mana plan fallback: <stage>` note (stage: `pips`, `cands`, `best`, `empty`, `assign`, `store` or `next`, the step that refused) stays for a fallback the greedy payment does complete.

The plan's candidates are the offered mana abilities whose yield it can state: unbranched `ADD_MANA` ops (constant, chosen-colour, or board-counted, with or without riders), multi-mana abilities whose offered choices each prove a yield on the board, and single forward `if / else` branches guaranteeing one unit of one type (`canon_mana.rs`, CR 605.3a). The planner also handles coupled mana chains (sources that cost mana), life-minimising costs, counter-cost abilities, extra mana from tapped-for-mana or sacrifice mana triggers, and abilities that sacrifice, tap or exile other objects (tried in a second pass after non-destructive `{T}` sources, CR 605.1a, 601.2g). Anything outside those shapes falls back to the greedy payment.

### Named gaps

A gap is a known difference this contract does not settle yet. Each has a name, a class and the change that closes it; closing one is a contract change (next section).

<details>
<summary>Full numbers: named gaps, 7 rows</summary>

| Gap | Class | Today | Closes when |
|---|---|---|---|
| **G1** creature-type order | question shape | closed (#2986): a creature type is `MODE` over its place in one fixed list, `tools/xengine/parity/golden/creature_types.tsv` (the program's creature names in byte order on one tab-separated line, CR 205.3m); gaussian reads the printed name off its program, which numbers every creature type (`Program::subtype_name`), and the follower maps its option label to the same place and withholds a word the list lacks (20 words gorge's vocabulary adds); both adapters check their copy against the file | the fixture row `choose-creature-type` |
| **G2** hybrid and Phyrexian announce | question shape | not posed: the leader takes the first split, writes the locked cost in `M`, and the follower takes the first split that fits it, else `X follow cost` (CR 107.4e, 107.4f) | a split the two engines can reach differently gets a canonical form, or this page states the payment rule as the form |
| **G3** non-shuffle chance | capability gap | any random result after the deal other than a shuffle (coin, die, random discard) excludes the game as `chance`; in a lockstep run a random discard follows the `c` record | the leader shares that result as side data, as `R` does for shuffles, and the follower forces it |
| **G4** kicked casts in the follower planner | capability gap | the gorge follower plans only plain, may-play, flashback and alternate-face casts, so it never lists a kicked cast; gaussian's kicked `CAST` is gated off (`XENGINE_KICKED_CASTS`) and, before #2583, the adapter answered the kicker "no" itself (#2568) | the follower plans the kicked cast as a payment action of its own; then the gate turns on and the stopgap retires |
| **G6** hybrid pip ask in the follower | capability gap | closed: the leader answers the pip ask with or without `--pay-trace`, and the follower answers its choose ask (`pay_G`, `pay_W`, ...) with its first option, both unposed, so the two sequences carry no record for it (`canon_flexpip.go`). Before it, the leader stopped `unsupported cast announce` and the follower `choose decision of kind "pay_G"` at the same decision, excluding the game (12-06 FDN runs) | closed |
| **G5** casts the follower planner declines for their cost's shape | capability gap | gorge's one-click planner declines an either-or additional cost and a target-dependent reduction (CR 601.2b, 601.2f), and its announce check asks the same planner; the follower lists such a cast from the potential-cast walk and begins it by floating the canonical-minimum set for the priced cost, then taking the board's cast (`canon_shape.go`), so its lands are tapped before targets are chosen where the leader taps them at CR 601.2g. The follower cannot defer the tapping by itself: both of gorge's routes into the CR 601.2g window, `Intent.Announce` (`ValidateCastAnnounce`) and `Intent.Payment` (`ValidateCastPayment`), re-plan the cast through the same one-click planner and refuse it, and the board lists the plain cast only once the pool pays it (2 heuristic bot-view games in the 12-06 runs) | gorge's announce check accepts a cast its potential-cast walk prices, so the follower can announce such a cast and pay it in the CR 601.2g window |
| **G7** a trigger's targets and its placement | question shape | when one seat places several triggers, gaussian asks each trigger's targets as that trigger is placed (CR 603.3d: the choices are made as it is put on the stack); gorge asks every placement first and the targets after; same choices, a different decision sequence (1 four-seat game per fixed and heuristic run, 12-06) | closed: place-then-target is the form (row `trigger-target-as-placed`); the follower plans each placement on a clone, poses that trigger's target and mode asks there before the next placement, and answers gorge's later asks from the plan, unposed (`canon_trigplan.go`) |

</details>

<details>
<summary>Full numbers: written drift to clean up, 3 rows</summary>

| Where | Drift | Contract |
|---|---|---|
| grain rule 2 in `xcanon.go`'s package docs | still the older "W, U, B, R, G then generic, lowest ref" payment rule | canon.rs grain rule 2: fewest creatures, fewest sources, ascending keys; 2a for a follower |
| canon.rs "Canonical action": owner of the object in `a` | read literally it gives `NO_ATTACK` an owner | both adapters write `0` for `NO_ATTACK`; this page and the fixtures say so |
| the `R` tag | `gx_policy::obs` uses `R` for a rollout record (`R g k sim actions`) and the parity trace uses it for a shuffle; both have five fields | a parity trace never carries obs records today; a trace version that mixes them renames one tag |

</details>

### Conformance fixtures

[`tools/xengine/parity/golden/decisions.tsv`](../../tools/xengine/parity/golden/decisions.tsv) holds one row per decision situation: the kind, the purpose, the options written symbolically, their packed and sorted bytes, the options hash a `D` record carries, and, where a hand-built input reaches the adapter, the native question each engine's adapter test poses. Three tests read it.

| Test | Checks | Run |
|---|---|---|
| [`canon_conformance.rs`](../../crates/gx-oracle/tests/canon_conformance.rs) | every row packs to its bytes and hash; owners only on objects; every act and kind has a row | `cargo test -p gx-oracle --test tests canon_conformance::` |
| [`canon_conformance_tests.rs`](../../crates/gx-bench/examples/xengine/canon_conformance_tests.rs) | the gaussian adapter's encoders give each row's options, one native position each | `cargo test -p gx-bench --bin xengine conformance` |
| [`canon_conformance_test.go`](../../tools/xengine/gorge-side/files/cmd/enginebench/canon_conformance_test.go) | the gorge adapter poses each row's options, of its kind | in a gorge tree with the overlay, `GX_GOLDEN_DIR` set |

The rows were seeded from the golden options vectors and the cases #2560, #2566, #2568 and #2583 added. Rows whose encoding needs a live store or game (a priority listing, a division, the kept order of an arrange) are pinned at the byte level only and carry `-` in an adapter column; the adapters' session tests cover them.

### Versioning

The contract changes in one pull request that carries all of it, or not at all.

![Versioning](img/26-versioning.svg)


1. **This page**: the code, the question-shape row, or the gap it closes.
2. **The fixtures**: a row in `decisions.tsv` for every new code or form, and new golden vectors when a hash, projection or policy byte moves.
3. **Both adapters**: the gaussian adapter (`crates/gx-bench/examples/xengine/`, `gx_oracle::canon`) and the gorge adapter (`tools/xengine/gorge-side/files/`, `internal/xcanon`), each passing the fixture test.
4. **The trace version** (`trace=` in the header) moves when a record's fields change; a new code inside `D` does not move it.

Codes are append-only: a new act takes an unused byte, a new flags bit an unused bit, and no byte changes meaning. A change that would alter what an existing trace means is a new trace version. A fixture row that changes is an owner-visible contract change, like a golden vector.

## The portable heuristic

A canonical policy sees only `CanonCtx` and sorted `u64` options while the projection stays an opaque hash, so `canon-fixed` and `canon-random` cannot inspect cards or permanents. Gaussian's native `heuristic` reads gaussian's `SeatView` with `chars` pulled, which exists on no other engine, so neither plays sensibly everywhere. To run one sensible bot across engines, each participating adapter builds a shared **bot view** ([`canon/view.rs`](../../crates/gx-oracle/src/canon/view.rs)) at each decision and answers with the **portable heuristic** (`canon-heuristic`, [`canon/heuristic.rs`](../../crates/gx-oracle/src/canon/heuristic.rs)). Today gaussian, gorge and dirac accept `canon-heuristic`; the third-party adapter accepts `canon-fixed` and `canon-random` and is skipped for `canon-heuristic` until it has a bot view.

![The portable heuristic](img/26-the-portable-heuristic.svg)

### The bot view

The bot view v1 encoding is little endian with a `u16` count before every list, and `BotView::hash` computes FNV-1a 64 over all eight parts. Life, lost flags, hand and library counts, controller, tapped state, damage, counters, attachments, zones and the stack zone come straight from `projection`.

<details>
<summary>Full numbers: bot view v1 bytes, 8 rows</summary>

| # | Part | Fields and widths | Source |
|---|---|---|---|
| 1 | `projection` | exact `Projection::bytes`; adapter sets `priority` to the answering seat | engine sync-point projection |
| 2 | `version` | `u8` = `1` (`VIEW_VERSION`) | constant |
| 3 | `seat` | `u8`, answering seat | decision context |
| 4 | `mulligans` | `u8`, mulligans this seat took this game (`0` in parity runs) | engine state |
| 5 | `hand` | `u16` count, then `CardFacts { card: u16, mana_value: u8, types: u8 }` (4 bytes), ascending `card` | answering seat's hand and facts file |
| 6 | `castable` | `u16` count, then `CardFacts` (4 bytes), ascending `card`, deduplicated | `a` of every `CAST` option not in `hand` and facts file |
| 7 | `perm` | `u16` count (matching projection battlefield count), then `PermFacts { power: i16, toughness: i16, types: u8, keywords: u8, status: u8, combat: u16 }` (9 bytes) | engine derived state, projection battlefield order |
| 8 | `declared` | `u16` count, then `Pick { creature: u16, other: u16 }` (4 bytes), pick order | earlier `ATTACK` or `BLOCK` picks of this declaration |

</details>

Bit fields and numeric bounds (undefined bits are always zero):

- **`types` (`view_types`):** `LAND` `0x01`, `CREATURE` `0x02`, `ARTIFACT` `0x04`, `ENCHANTMENT` `0x08`, `PLANESWALKER` `0x10`, `INSTANT` `0x20`, `SORCERY` `0x40`, `BATTLE` `0x80`.
- **`keywords` (`view_kw`, current after CR 613 layers; bits 6 to 7 zero):** `FLYING` `0x01`, `REACH` `0x02`, `DEATHTOUCH` `0x04`, `MENACE` `0x08`, `HASTE` `0x10`, `DEFENDER` `0x20`.
- **`status` (`view_status`; bits 2 to 7 zero):** `ATTACKING` `0x01`, `SICK` `0x02` (not continuously controlled since its controller's most recent turn began, CR 302.6, ignoring haste). `combat` carries the defender ref while attacking, else `REF_NONE` (`0xFFFF`); `power` and `toughness` are current CR 208.3 values after CR 613 layers, clamped to `i16`.

Static **card facts** come from one `facts.tsv` written by gaussian's driver beside the start file (never committed): a `# facts/1` header followed by tab-separated `deck`, `index`, `mana_value` (`0..=255`) and `types` (two lowercase hex digits). A dealt ref joins through `dealt_index` (`dealt_seat` and `dealt_pos` into the start line's card list), while created objects have no row and read `(0, 0)`. Hidden information stays masked: only the answering seat's hand is listed, facts are joined only for `hand` and `castable`, and battlefield permanents carry engine-computed current values so a face-down permanent reads as the 2/2 it is (CR 708.2).

Three adapter obligations (grain rules 7 to 9) extend the canonical contract:

- **Grain rule 7 (pre-declaration snapshot):** during an attack or block declaration, every bot view holds the state before the first pick while `declared` carries the picks made so far in pick order (an adapter whose engine applies each pick immediately caches the pre-declaration state).
- **Grain rule 8 (`B` and `U` trace records):** emit one `B` record (`view-hash`) before each `D` answered by `canon-heuristic`, after any `S` at that `k`, plus a verbose `U` record with the raw hex bytes; neither enters the perf-mode `rolling` digest (letters are clear of `gx-policy::obs` records `A V Q K W R H T`).
- **Grain rule 9 (missing facts):** a dealt ref with no row in `facts.tsv` stops the game with `X ... unencodable facts`.

One sync-point rule completes them, so every driver's stream indexes the same way:

- **`S` records:** one after the starting player is chosen, one before every Priority `D` (`k = 0` included), one at game end; two `S` at one `k` are expected (the opening one and the first priority one), and `parity.py` indexes a `P` by stream position, so the repeat is harmless.

### Decision rules

`canon_heuristic(view, options, kind, purpose, seed) -> u16` is stateless, integer-only, allocation-free, never panics, and breaks ties by lowest canonical option index. Combat checks define `pw` as power, `rt` as toughness minus damage, `survives(x, y)` as `pw(y) <= 0` or (`y` lacks deathtouch and `pw(y) < rt(x)`), and `kills(x, y)` as `pw(x) > 0` and (`x` has deathtouch or `pw(x) >= rt(y)`).

<details>
<summary>Full numbers: canon-heuristic rules by decision kind, 6 rows</summary>

| Decision kind | Rule |
|---|---|
| `mulligan` (`MULLIGAN`) | Keep if `hand` has 2 to 5 lands or `mulligans >= 1`, else mulligan (first matching option; else `0`). |
| `priority` (`PRIORITY`) | Pass if the stack zone is non-empty. In own precombat or postcombat main phase: first `PLAY_LAND`, else the non-instant `CAST` of highest `mana_value`, else pass. In an opponent's end step: the instant `CAST` of highest `mana_value`, else pass. Otherwise pass (never `ACTIVATE`). |
| `attack` (`ATTACK`) | Focus `F` is the live opponent with lowest life; ties break over tied seats ascending via `seed::draw(seed, seat, turn, FOCUS_SALT, count)` (`FOCUS_SALT` matches `tag::TIEBREAK`, ordinal = turn number so one declaration keeps one focus; [Seeding](../seeding.md)). Attack `F` when `pw(c) > 0` and either lethal (sum of `max(pw, 0)` of own untapped non-defender creatures that are not sick or have haste `>= life(F)`) or safe (no untapped creature of `F` able to block `c` — flying needs flying or reach — both survives `c` and kills `c`); else no attack. |
| `block` (`BLOCK`) | Consider `BLOCK` options whose attacker is on the battlefield, not yet in `declared`, and lacks `MENACE`. Pick the highest-power attacker that `b` survives and kills; else, if unblocked incoming attackers at this seat total `>= life(me)`, pick the highest-power eligible attacker (chump); else no block. |
| `choose` (`CHOOSE`) | If any `TARGET` option exists: lowest-life live opponent seat; else highest-power opponent creature; else highest-power own creature; else index `0`. |
| `order` and any other (`ORDER`, `_`) | Index `0` (yes before no, lowest mode, smallest number, canonical trigger order). |

</details>

**Deliberately not done:** activated abilities, responses on a non-empty stack zone, choosing `X` or modes (always index `0`), ordering triggers, attacking planeswalkers or battles, double-blocking, first strike, double strike, trample, lifelink, indestructible, predicting effects, holding back blockers, or keeping memory between decisions.

### Equality across copies

Two implementations run the same contract and are pinned against shared golden files so any divergence separates engine rules bugs from adapter or policy drift:

- **Two copies:** the Rust copy in [`crates/gx-oracle/src/canon/heuristic.rs`](../../crates/gx-oracle/src/canon/heuristic.rs) (`core`-only, compiled by gaussian today; the third-party adapter does not yet wire `canon-heuristic`) and the Go copy in `xcanon` (run by gorge and dirac).
- **Two golden files:** [`botview.tsv`](../../tools/xengine/parity/golden/botview.tsv) (`name view_json view_hex view_hash`) and [`heuristic.tsv`](../../tools/xengine/parity/golden/heuristic.tsv) (`name seed kind purpose options view_hash expected view_json`) under `tools/xengine/parity/golden/`. Rewriting either with `GX_WRITE_GOLDEN=1` from Rust is an owner-visible contract change.
- **Readers:** Rust [`botview_golden.rs`](../../crates/gx-oracle/tests/botview_golden.rs) and [`heuristic_golden.rs`](../../crates/gx-oracle/tests/heuristic_golden.rs); Go `internal/xcanon/heuristic_test.go` (`TestGoldenBotView` and `TestGoldenHeuristic` under `GX_GOLDEN_DIR`); Python [`test_parity.py`](../../tools/xengine/parity/test_parity.py), which decodes every `view_hex` in `botview.tsv` back to its JSON and verifies `botview` and `policy` divergence fixtures.
- **Divergence classes (`parity.py`):** [`parity.py`](../../tools/xengine/parity/parity.py) walks each game's `D`, `S`, `B`, `E` and `X` records in file order with `O`, `P`, `U`, `C`, `F` and `M` as side data. A differing `S` is `projection` (or `start` at `k = 0`, or `payment` when only tapped flags or mana pools differ). A differing `B` before `D` is `botview`, with differing field names decoded from `U` bytes (a facts-join or `declared` difference is an adapter bug; a `perm.*` difference is rules triage). Matching `B` with differing `D` options is `options`. Matching `B` and `D` options with a differing `chosen` index is `policy`, which now strictly means the two bot copies disagree on identical input; when `O` and `U` are present at `k`, `parity.py` emits `detail.repro` with the exact inputs of the missing `heuristic.tsv` golden row. An `X follow` at or before the first difference is the class `follow` (detail `<side>:<token>`), never an exclusion: the follower stopped because it could not take the leader's `M` step. A `payment` class in a pair whose header carries `pay=follow` gains the field suffix ` after-follow`, so a run can count it as a driver defect rather than noise. A `C` that differs where `D` and `S` agree is `chars` (each permanent's power, toughness, types and colours after the layers; `F` names the fields).
- **Native `heuristic`:** gaussian's native `gx_policy::Heuristic` stays frozen as gaussian's native yardstick (it answers native mana windows and declarations); new playing rules go into `canon-heuristic`.

Rules designed here: None.

## Read-sets, write-sets, cost

| Property | Contract |
|---|---|
| read-set | `SeatView` (store zones, seat records, pending legal list; pulled `chars` only when `Info::needs_chars` is set), or `FullView` for `ClairvoyantPolicy` |
| write-set | the policy's own fixed-size memory (`Info::memory_bytes`); never mutates the store or `derived` |
| allocations | none in `choose`, `answer`, `answer_with` (`NoSink`) or `answer_clairvoyant`; verified under `gx_alloc::check::arm()` |
| cost per decision | isolated Callgrind `Ir` per decision and `Replay` differencing per baseline live on [Policy cost](../policy-cost.md) |

## How the reference engines do it

gorge defines a seat contract, a shared `botpolicy` package, a registry, and dirac's canonical oracle; Forge, XMage and phase.rs each wire bots through their own internal player controller without a shared masked-view policy trait. Verdict for gorge: partial (sound separation of seat policies and canonical oracle, but native seats can read live engine state by convention and bots carry mutable RNG state).

<details>
<summary>Full numbers: gaussian against gorge, 8 rows</summary>

| Point | gorge (`28d54c578e`) | gaussian |
|---|---|---|
| seat method | [`seat.Seat.Decide(ctx, View, Decision) (Intent, error)`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/seat/seat.go#L18) | `choose(&SeatView, &Pending, &Ctx) -> u16`; deadlines and errors stay in `gx-server` |
| hidden-info fence | redacted view, but trusted native seats can reach the live engine | enforced by type: `SeatView` vs separate `ClairvoyantPolicy` over `FullView` |
| one copy of a policy | [`botpolicy`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/botpolicy/policy.go#L1) pinned across adapters | one copy in `gx-policy`, server `native-fixed` pinned to wire bot by event hash |
| randomness | [`heuristic.Bot`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/heuristic/bot.go#L32) carries `*rand.Rand`; [`env.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/env.go#L46) derives seat/root seeds | stateless `draw` from one SplitMix64 decision-seed primitive ([Seeding](../seeding.md)) |
| registry metadata | [`registry.Info`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/bots/registry.go#L32) with option precedence and runtime type assertions | static `Info` flags checked at table setup; `Baseline` value enum |
| parity policy | dirac's [`oracle.Policy`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/oracle/policy.go#L13) over canonical actions | `gx_oracle::canon::CanonPolicy` over sorted `u64` actions |
| parity execution | dirac in-process [`lockstep`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/dirac/oracle/lockstep.go#L314) | offline lockstep by trace across four engines and languages |
| fixed start deal | [`rules.Config.Start`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/engine.go#L108) | shared `start.jsonl` emitted by gaussian's driver (`--start-out`) |

</details>

## References

- [Bots and policies](../policies.md): the public reader hub, quick-start code and parity status.
- [Writing a bot](../bot-howto.md): the how-to for an outside author, with a worked bot that wraps the default one.
- [Seeding](../seeding.md): SplitMix64 decision-seed derivation, domain-separation tags and golden vectors.
- [Policy cost](../policy-cost.md): measured Callgrind `Ir` per decision and `Replay` differencing.
- [12 state blob](12-state-blob.md): sync points, [D22](00-decisions.md) intents and seat-view redaction.
- [17 wire protocol](17-wire-protocol.md): live server sessions, wire bot seats and refusal of clairvoyant seats.
- [22 encoders](22-encoders.md): encoder schemas, hashes, hidden-information conformance tests, and the built `SeatView`, `FullView` and `rows/1` layout with a worked priority decision.
