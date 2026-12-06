# Policies: bots, drivers and cross-engine parity

A **policy** is one Rust trait (`gx_policy::Policy`) that answers a single decision for one seat from what that seat may know. A **driver** owns stores, stepping, seeds, forks, batching and counts; it calls the policy and never hands it a store handle. Cross-engine **parity runs** translate each engine's decisions into a shared canonical vocabulary so four engines play the same deals and report the first place they disagree.

```mermaid
flowchart LR
  subgraph drivers["Drivers: games, seeds, forks, counts"]
    BR["bench runner<br/>gx-bench"]
    PD["parity driver<br/>xengine example"]
    SV["server session<br/>gx-server"]
    SC["scenario runner<br/>gx-scenario"]
  end
  subgraph core["Engine: gx-core, gx-state"]
    SA["step, apply"]
    CS[("ChanceSource,<br/>journal, Scratch")]
  end
  subgraph pol["gx-policy"]
    P["choose"]:::key
  end
  OT["out-of-tree policies"]:::engine
  drivers -->|step, apply| SA
  SA -.-> CS
  drivers -->|"SeatView, Pending, Ctx"| P
  P -->|index| drivers
  OT -.->|impl Policy| P
```

Terms: [glossary](../glossary.md). Where this page disagrees with [D1 to D24](00-decisions.md), the decision wins. The reader guide and consolidated hub is [Bots and policies](../policies.md).

## Rules designed here

None. This page homes no rule id. What a seat may know is CR 400.2 and 708.5, designed in [12](12-state-blob.md) ("Redact") and computed by `gx-view::seat_view`; the answering seat is CR 724.5, designed in [04](04-control-stack.md).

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

```mermaid
flowchart LR
  ST[("store and derived")]:::store --> SV["SeatView<br/>masked default"]
  ST --> FV["FullView<br/>clairvoyant only"]
  SD[("decision seed")]:::data --> DR["draw"]
  SV --> PO["Policy::choose"]:::key
  DR -.-> PO
  FV --> CL["ClairvoyantPolicy"]
  DR -.-> CL
  PO & CL -->|"index u16"| AN["clamp and apply"]
```

- **Input.** `choose` receives only the answering seat's `SeatView` (CR 724.5: `Pending::answerer`), the `Pending` decision (its kind, topic, posing frame and legal action codes in canonical legal order), and the driver-filled `Ctx`. A policy that reads derived numbers (power, toughness, types, mana value) sets `Info::needs_chars`; the driver pulls `gx_view::chars` before constructing the view and charges that pull to the policy.
- **Output.** One `u16` index into `p.codes`, clamped below `d.count` by `gx_policy::answer`. Because combat declarations are posed one creature at a time ([D16](00-decisions.md)), no multi-answer intent type is needed at the policy seam.
- **Randomness as `draw`.** Game randomness belongs to the driver's `ChanceSource` ([03](03-events-journal.md)). Policy randomness comes only from `gx_policy::draw(cx, salt, bound)`, a pure function of `(game seed, seat, decision ordinal, domain-separation tag)` with zero carried state; see [Seeding](../seeding.md) for the SplitMix64 contract, tag table and golden vectors.
- **Forced decisions.** `forced(kind)` is offered a decision with exactly one legal action, without a view. `true` means the policy has updated its memory exactly as `choose` would have there, and the driver answers 0 (the only index the clamp can return) without building a view or calling `choose`; the default `false` asks as usual. The driver still makes the `chars` pull `Info::needs_chars` asks for. `heuristic` and `hbot` take a priority decision whose only action is the pass (CR 117.3d); the search walk and settle use it, which removes most of their asks ([policies](../policies.md)).
- **Per-game memory.** A policy may keep fixed-size memory cleared by `reset(seed, seat)` and declared in `Info::memory_bytes`. `Policy` stays object safe (`dyn Policy`), while every in-tree baseline derives `Clone` so forking drivers bound `P: Policy + Clone`.
- **Hidden information by type.** `SeatView` keeps its `Board` private, never exposes a slot number, and refuses another seat's decision (`NotAnswerer`). A **clairvoyant policy** that inspects every hidden zone must implement the separate trait `ClairvoyantPolicy` over `gx_encode::FullView` (`gx_policy::answer_clairvoyant`). Drivers pick the **view mode** at run time (`ViewMode`: `--view=masked` default, or `--view=clairvoyant`), never via a Cargo feature; parity runs are masked-only, and `gx-server` refuses clairvoyant seats at live tables. See [State encoding](../state-encoding.md#masked-versus-clairvoyant-views) for the exact layouts and compile-time and permutation proofs.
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
| `heuristic` | yes | yes | yes | 24 | Keep 2 to 5 lands (mulligan once); play lands; sorceries precombat, non-instants postcombat, instants at opponents' end steps by highest mana value; safe/lethal attacks at the lowest-index seat tied at the lowest life, profitable/chump blocks, target selection, `tag::TIEBREAK` tie-breaker (targets only). |

## Canonical decisions

[D22](00-decisions.md) defines engine-neutral **intents** between L0 sync points, checked by full [12](12-state-blob.md) state-blob hashes. Until every reference engine has a blob exporter and a live harness, phase-1 parity runs refine D22 in `gx-oracle::canon` and `gx-oracle::trace` (both `core`-only files so standalone adapters can compile them directly).

```mermaid
flowchart LR
  D["gaussian deals"] --> SF[("start file")]
  SF --> GA["gaussian"] & GO["gorge"] & DI["dirac"] & TP["third-party"]:::engine
  GA & GO & DI & TP --> AD["adapter:<br/>canonical decision"]
  AD --> PO["canon policy"]:::key
  PO --> AD
  AD --> TR[("trace per engine")]
  TR --> CMP{"first differing<br/>line?"}
  CMP -->|none| ID["identical game"]
  CMP -->|k| CL["classify, triage"]
```

Instead of translating compound intents live, gaussian deals once into a shared JSON Lines start file (`--start-out`), every engine adapter translates each posed decision into a sorted list of `u64` **canonical actions** naming objects by **deal id**, and one pure `CanonPolicy` (`canon-fixed` or `canon-random`) picks an index. Because the policy depends only on what each `D` record captures, offline trace comparison (`tools/xengine/parity/parity.py`) stops at the exact line where a live lockstep run would stop, and the **sync-point projection hash** (`S`) stands in for 12's blob hash.

<details>
<summary>Full numbers: canonical decision parts, 7 rows</summary>

| Part | Encoding |
|---|---|
| object ref (`u16`) | `0..=7` seats; `16 + seat*128 + pos` for dealt cards (`pos` = commanders, hand, library top first); `0x4000 + n` for created objects (by source ref, then effect order); `0xFFFF` none |
| action (`u64`) | `act:8 \| a:16 \| b:16 \| x:16 \| flags:8`; `flags` bits `0..=3` carry `owner_seat + 1`; options sorted ascending |
| decision (`D`) | `game`, canonical ordinal `k`, `seat`, `kind` (priority, mulligan, attack, block, choose, order, arrange, division, unless), `purpose`, option count `n`, FNV-1a 64 `options-hash`, `chosen` index, chosen `action` |
| grain rules | mana abilities unlisted; engine auto-pay or canonical payment (`W, U, B, R, G` then generic from lowest-ref untapped source); single-option decision elision counted in `E`; one attacker/blocker per decision in ascending ref; CR 601.2 cast order; one trigger placement per decision; an arrange, a division and an unless election are sequences of small decisions (a destination per card, a point of damage per pick, a pay/decline pair) |
| projection (`S`) | at each sync point: turn, turn step, active/priority seat, per-seat life/lost/poison/counts/tax/commander damage, sorted graveyard/exile/command refs, sorted battlefield entries, top-down stack zone refs; FNV-1a 64 hash |
| trace lines | `#` header (includes `view=masked\|clairvoyant`, `trace=2`, and `pay=lead\|follow` when a run names a payment leader), `D`, `S`, `E` (winner, turns, canonical/native/elided counts; `D`/`S`/`E` form the perf-mode rolling digest), `X` exceptions, `O`/`P` verbose extras, `B`/`U` bot-view records, `M` payment records (side data: the steps, locked cost and pool a leader paid, plus the optional `offer` set of sources its window offered — report-only, XPAY5) |
| start file | JSON Lines per game (`schema`, `game`, `seed`, `first`, `life`, per-seat `deck` filename and 0-based `commanders`/`hand`/`library` indices; no card names) |

</details>

See [State encoding](../state-encoding.md#the-canonical-decision-encoding) for every action byte, the 39-row bit-level reference and a worked trace example; golden vectors in [`tools/xengine/parity/golden/`](../../tools/xengine/parity/golden/policy.tsv) pin both the Rust and Go copies.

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

The plan's candidates are the offered mana abilities that cost only `{T}` and whose yield it can state: a constant `ADD_MANA` effect, or one unit of one type that both arms of a single forward `if / else` guarantee (CR 605.3a), which is what `gx-compile::routine::flow` emits for a conditional amount. The branch's predicate is read by the engine at activation, never by the plan, so the plan counts the arm both arms add and no more, exactly as `control::activate::potential::branch` credits the engine's own autopay. A branch with different types in its two arms, or a source costing more than `{T}`, is left to the greedy payment.

## The portable heuristic

A canonical policy sees only `CanonCtx` and sorted `u64` options while the projection stays an opaque hash, so `canon-fixed` and `canon-random` cannot inspect cards or permanents. Gaussian's native `heuristic` reads gaussian's `SeatView` with `chars` pulled, which exists on no other engine, so neither plays sensibly everywhere. To run one sensible bot across engines, each participating adapter builds a shared **bot view** ([`canon/view.rs`](../../crates/gx-oracle/src/canon/view.rs)) at each decision and answers with the **portable heuristic** (`canon-heuristic`, [`canon/heuristic.rs`](../../crates/gx-oracle/src/canon/heuristic.rs)). Today gaussian, gorge and dirac accept `canon-heuristic`; the third-party adapter accepts `canon-fixed` and `canon-random` and is skipped for `canon-heuristic` until it has a bot view.

```mermaid
flowchart LR
  GA["gaussian, gorge, dirac"] --> AD["engine adapter"]
  TP["third-party engine<br/>(no bot view yet)"]:::engine -.-> AD
  FF[("facts file")] -.-> AD
  AD --> PR[("projection")] & HA[("hand")] & CA[("castable")] & PM[("perm")] & DC[("declared")]
  PR & HA & CA & PM & DC --> BV["bot view"]:::key
  BV --> CH["canon-heuristic"]
  CH --> IX["option index"]
```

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
- **Divergence classes (`parity.py`):** [`parity.py`](../../tools/xengine/parity/parity.py) walks each game's `D`, `S`, `B`, `E` and `X` records in file order with `O`, `P`, `U` and `M` as side data. A differing `S` is `projection` (or `start` at `k = 0`, or `payment` when only tapped flags or mana pools differ). A differing `B` before `D` is `botview`, with differing field names decoded from `U` bytes (a facts-join or `declared` difference is an adapter bug; a `perm.*` difference is rules triage). Matching `B` with differing `D` options is `options`. Matching `B` and `D` options with a differing `chosen` index is `policy`, which now strictly means the two bot copies disagree on identical input; when `O` and `U` are present at `k`, `parity.py` emits `detail.repro` with the exact inputs of the missing `heuristic.tsv` golden row. An `X follow` at or before the first difference is the class `follow` (detail `<side>:<token>`), never an exclusion: the follower stopped because it could not take the leader's `M` step. A `payment` class in a pair whose header carries `pay=follow` gains the field suffix ` after-follow`, so a run can count it as a driver defect rather than noise.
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
- [Writing a bot](../bot-authors.md): the how-to for an outside author, with a worked bot that wraps the default one.
- [Seeding](../seeding.md): SplitMix64 decision-seed derivation, domain-separation tags and golden vectors.
- [State encoding](../state-encoding.md): `SeatView`, `FullView`, `rows/1` blocks and canonical decision bit layouts.
- [Policy cost](../policy-cost.md): measured Callgrind `Ir` per decision and `Replay` differencing.
- [12 state blob](12-state-blob.md): sync points, [D22](00-decisions.md) intents and seat-view redaction.
- [17 wire protocol](17-wire-protocol.md): live server sessions, wire bot seats and refusal of clairvoyant seats.
- [22 encoders](22-encoders.md): encoder schemas, hashes and hidden-information conformance tests.
