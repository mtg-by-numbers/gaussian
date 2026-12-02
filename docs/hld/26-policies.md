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
- **Per-game memory.** A policy may keep fixed-size memory cleared by `reset(seed, seat)` and declared in `Info::memory_bytes`. `Policy` stays object safe (`dyn Policy`), while every in-tree baseline derives `Clone` so forking drivers bound `P: Policy + Clone`.
- **Hidden information by type.** `SeatView` keeps its `Board` private, never exposes a slot number, and refuses another seat's decision (`NotAnswerer`). A **clairvoyant policy** that inspects every hidden zone must implement the separate trait `ClairvoyantPolicy` over `gx_encode::FullView` (`gx_policy::answer_clairvoyant`). Drivers pick the **view mode** at run time (`ViewMode`: `--view=masked` default, or `--view=clairvoyant`), never via a Cargo feature; parity runs are masked-only, and `gx-server` refuses clairvoyant seats at live tables. See [State encoding](../state-encoding.md#masked-versus-clairvoyant-views) for the exact layouts and compile-time and permutation proofs.
- **Observability and registry.** `gx_policy::answer_with` reports each decision and optional `obs::Note` to a generic `obs::Sink` whose `NoSink` (`ON = false`) compiles out completely. `gx_policy::registry` exposes every registered baseline as the value enum `Baseline` (no `Box<dyn Policy>` allocation) through `names()`, `baseline(name)` and `info(name)`.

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
| determinism | pure in `(view, pending, ctx, memory)`; `draw` only | `gx-policy` test: solo game matches game inside a batch |
| no allocation on the hot path | fixed-size memory, no `Vec` in `choose` | armed-allocator test (`gx_alloc::check::arm()`) per baseline |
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
| `heuristic` | yes | yes | yes | 24 | Keep 2 to 5 lands (mulligan once); play lands; sorceries precombat, non-instants postcombat, instants at opponents' end steps by highest mana value; safe/lethal attacks, profitable/chump blocks, target selection, `tag::TIEBREAK` tie-breaker. |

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
| decision (`D`) | `game`, canonical ordinal `k`, `seat`, `kind` (priority, mulligan, attack, block, choose, order), `purpose`, option count `n`, FNV-1a 64 `options-hash`, `chosen` index, chosen `action` |
| grain rules | mana abilities unlisted; engine auto-pay or canonical payment (`W, U, B, R, G` then generic from lowest-ref untapped source); single-option decision elision counted in `E`; one attacker/blocker per decision in ascending ref; CR 601.2 cast order; one trigger placement per decision |
| projection (`S`) | at each sync point: turn, turn step, active/priority seat, per-seat life/lost/poison/counts/tax/commander damage, sorted graveyard/exile/command refs, sorted battlefield entries, top-down stack zone refs; FNV-1a 64 hash |
| trace lines | `#` header (includes `view=masked\|clairvoyant`, `trace=2`), `D`, `S`, `E` (winner, turns, canonical/native/elided counts; `D`/`S`/`E` form the perf-mode rolling digest), `X` exceptions, `O`/`P` verbose extras, `B`/`U` bot-view records |
| start file | JSON Lines per game (`schema`, `game`, `seed`, `first`, `life`, per-seat `deck` filename and 0-based `commanders`/`hand`/`library` indices; no card names) |

</details>

See [State encoding](../state-encoding.md#the-canonical-decision-encoding) for every action byte, the 29-row bit-level reference and a worked trace example; golden vectors in [`tools/xengine/parity/golden/`](../../tools/xengine/parity/golden/policy.tsv) pin both the Rust and Go copies.

When two traces differ, `parity.py` names the **first divergence** and its class:

<details>
<summary>Full numbers: first-divergence classes, 10 rows</summary>

| Class | Seen as | Usually | Action |
|---|---|---|---|
| `start` | `S` at `k = 0` differs | adapter setup (deal, commander, life) | fix the adapter |
| `unencodable` | `X ... unencodable` line | adapter vocabulary gap (excluded from rate) | extend `canon` |
| `payment` | `S` differs only in tapped flags or mana pool | adapter auto-pay choice | apply canonical payment rule |
| `policy` | same `options-hash`, different `chosen` | drift in a policy copy | check golden vectors |
| `sequence` | different record tag, `k`, `seat`, `kind` or `purpose` | grain mismatch or turn/trigger rule | triage |
| `options` | same decision, different `n` or `options-hash` | rules: legality, timing, affordability | triage |
| `projection` | same decisions, `S` hash differs | rules: resolution, triggers, SBA, combat | triage |
| `terminal` | `E` differs or one trace ends early | rules: loss or win conditions (CR 104, 903.10a) | triage |
| `chance` | `X ... chance` before `k` | post-deal randomness (excluded in phase 1) | count; filter deck |
| `stall` | `X ... stall` line | capacity or turn cap (excluded, never a pass) | count; diagnose stall |

</details>

Triage never uses majority vote. Every rules-class divergence (`sequence`, `options`, `projection`, `terminal`) is checked against a CR id: a gaussian error becomes an issue with a failing `gx-scenario` repro using stand-in cards; a gorge or dirac error goes to a gorge ticket; a third-party engine error stays in the untracked run report.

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
- [Seeding](../seeding.md): SplitMix64 decision-seed derivation, domain-separation tags and golden vectors.
- [State encoding](../state-encoding.md): `SeatView`, `FullView`, `rows/1` blocks and canonical decision bit layouts.
- [Policy cost](../policy-cost.md): measured Callgrind `Ir` per decision and `Replay` differencing.
- [12 state blob](12-state-blob.md): sync points, [D22](00-decisions.md) intents and seat-view redaction.
- [17 wire protocol](17-wire-protocol.md): live server sessions, wire bot seats and refusal of clairvoyant seats.
- [22 encoders](22-encoders.md): encoder schemas, hashes and hidden-information conformance tests.
