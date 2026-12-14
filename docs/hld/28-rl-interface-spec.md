# RL Engine Interface Specification

**Status: proposed (aligns gaussian with the cross-engine RL standard proposal and SpellBench v2).** This specification defines how gaussian exposes decisions, redacted state, entity identity, search, replay, and batched evaluation without compromising its `no_std`, allocation-free core. Every requirement maps explicitly to sections `§1` through `§11` of the [MTG Engine Standard for Reinforcement Learning](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/engine-standard-proposal.md) and the companion [MageZero GNN Spec](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/magezero-gnn-spec.md).

Terms: [glossary](../glossary.md). Decisions [D1 to D31](00-decisions.md) win where any page disagrees. This page builds directly on [22 encoders](22-encoders.md), [26 policies](26-policies.md), and [27 decision API](27-decision-api.md).

<div class="stats"><a class="stat" href="#architecture"><span class="stat-q">Core boundary</span><span class="stat-v">no_std</span><span class="stat-u">zero heap alloc in core crates</span><span class="stat-c">gx-state, gx-view, gx-core</span></a><a class="stat" href="#compliance-map"><span class="stat-q">Standard §1–§11</span><span class="stat-v">11 / 11</span><span class="stat-u">2 Built · 1 Proto · 6 Partial · 2 Plan</span><span class="stat-c">6 targeted amendments proposed</span></a><a class="stat" href="#5-search-support"><span class="stat-q">Fork ceiling</span><span class="stat-v">128 KB</span><span class="stat-u">max Copy store + derived at 4 seats</span><span class="stat-c">D6 undo marks · Scratch never forked</span></a><a class="stat" href="#delivery-roadmap"><span class="stat-q">Delivery plan</span><span class="stat-v">8 slices</span><span class="stat-u">Slice 1 built · 0 protected paths</span><span class="stat-c">&lt; 750 changed lines per standalone PR</span></a></div>

## Rules designed here

None. This page homes no rule id. It specifies the outward interface contract over rules already homed in [04 control stack](04-control-stack.md), [10 combat](10-combat.md), [12 state blob](12-state-blob.md), [22 encoders](22-encoders.md), [26 policies](26-policies.md), and [27 decision API](27-decision-api.md).

## Architecture

![Three-tier private vs. public RL interface boundary showing engine-private store/derived/Scratch, the public contract across sections §1–§11, and engine-agnostic consumers.](img/28-architecture-stack.svg)

The engine keeps all rules state, derived caches, and solver buffers strictly private behind the `no_std` fence. Only the public contract—factorized decisions, masked seat views with per-viewer handles, opaque `Copy` forks, chance tapes, and canonical traces—crosses to external RL loops, `SpellBench v2`, and CPU search.

### Glossary of terms

- **`store`** *(Engine-private)* — the flat, pointer-free `Copy` buffer holding canonical rules state (object slots, hidden hands and libraries, counters, control stack, undo marks). Never exposed across the API.
- **`derived`** *(Engine-private)* — the lazily refreshed cache of CR 613 layer characteristics (power, toughness, types, keywords), continuous effects (`ce`), and trigger/replacement indexes (`trig_index`, `repl_index`). Never exposed directly.
- **`Scratch`** *(Engine-private)* — caller-owned per-thread working memory (`D2`) for the layer walk, event staging, and `BlockProblem` flow solver; cleared each step and never forked.
- **`SeatView` vs. `FullView`** *(Public seam, `§11`)* — read-only state projections over the store. `SeatView` hides opponents' hands, library orders, and raw slot indices; `FullView` provides perfect information for research and debugging only.
- **`ObjRef` / `incarnation`** *(Engine-private)* vs. **per-viewer handle** *(Public seam, `§10`)* — internal `(slot, incarnation)` increments on every `ZoneMove` (`CR 400.7`); callers see only a keyed per-viewer handle `H(K_v, slot, inc)` that stays stable within a zone and rotates across hidden moves and shuffles.
- **Undo mark** *(Engine-private backing `§1`, `§5`)* — journal checkpoint (`D6`) stored in the `store` so an unpayable cast or illegal combat declaration rolls back in place without copying buffers.
- **Chance tape** *(Public seam, `§9`)* — explicit recorded `Shuffle` orders (`CR 701.24a`) and `Chance` outcomes (`CR 705.1`, `CR 706.1`) enabling byte-identical replay across engines with different PRNG implementations.
- **Out-of-band card templates** *(Public seam, `§3`)* — static printed ability, cost, and effect metadata joined once at startup by `(Oracle ID, face, ability ordinal)` outside the hot-path store.

## Compliance map

![Compliance board for MageZero standard sections §1 through §11 showing Built, Prototyped, Partial, and Planned status, concrete mechanisms, and proposed working-group amendments.](img/28-compliance-map.svg)

Every section (`§1`–`§11`) of the [engine standard proposal](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/engine-standard-proposal.md) maps to an explicit gaussian seam and tracking slice. Six sections carry targeted working-group amendment proposals before cross-engine freeze.

<details>
<summary>Full numbers: compliance matrix §1 to §11, 11 rows</summary>

| Proposal section | Requirement | gaussian contract | Status | Tracking slice |
|---|---|---|---|---|
| `§1` Factorized decision interface | Reusable small decision kinds; factorized combat, sets, and ordering | Core frames pose extendable steps; sets use `(min, max)` pick lists; combat adds exact `can_skip` + `options_excluding` | Partial | Slice 1 (`216bee5da`), PRs 2a, 2c, 3a, 3b |
| `§2` Opt-in heuristic decisions | Manual mana, priority, and micro-decisions optional; forced actions elidable | Explicit mode profile (`mana_mode`, `auto_pass_forced`, `elide_single_option`, `manual_combat_damage`) | Partial | Slice 4 (`autopay` `class::MANA` filter) |
| `§3` Full functional game state | Derived properties, abilities, counters, relations, static semantics | Zero-alloc `SeatView` + `SeatView::extra` (`00cbe30f3`) + layer-6 grants + CR 607 links + out-of-band `(Oracle ID, face, ability)` templates | Partial | Slice 4 (`SeatView` completeness) |
| `§4` SpellBench support | Standardized cross-engine agent evaluation | Clean-room SpellBench v2 NDJSON engine codec (`n2` two-seat build, D30) with N-seat extension path | Planned | Phase 2 (`gx-spellbench`) |
| `§5` Search support | Non-mutating branching, cheap copy or reversible transitions | Flat `Copy` store + `derived` fork (`gx-search::fork`), D6 undo marks, `Scratch`, `SeatRoot` | Built | Complete |
| `§6` Legality validation | Cross-engine validation resolved against the CR with regression tests | CR ledger + mutants (`gx-scenario`), `gx-oracle::canon` lockstep, `gx-vizier` compliance adapter | Partial | Non-family partner runs |
| `§7` GPU-accelerated RL pipelines | Batched GPU policy/value inference across concurrent games or search | Async double-buffered UDS batcher + batched IS-MCTS; framework-agnostic binary framing | Prototyped | Promote from `experiments/entity-rl` |
| `§8` Persistent game-state recording | Offline-inspectable trajectories with candidates, choices, outcomes, search stats | Archival `gxgame/1` replay tapes (with chance tape + search stats) plus optional materialized `gxtrain/1` shards | Partial | Extend `gx-log` search-stats export |
| `§9` Deterministic gameplay | Same initial state, seed, and decisions yield identical games | `ChanceSource::Rng` + pure `gx_policy::draw` within engine; `ChanceSource::Tape` for cross-engine replay | Built | Complete |
| `§10` Stable entity identifiers | Consistent intra-state references and cross-step tracking | CR 400.7-scoped per-viewer handles over `(slot, incarnation)` minted on visibility, rotated on move/shuffle | Planned | Slice 4 (edge handle layer) |
| `§11` Configurable visibility | Perfect info, player-perspective masked view, consistent hidden-info sampling | `FullView` vs type-enforced `SeatView` + `gx-encode::kit` permutation proofs + `Redeal::world_of` | Partial | Edge observation memory + belief pins |

</details>

## Contract by proposal section

### `§1` Factorized decision interface

![Combat factorization comparison between native extendable pair pick-lists and exact sequential per-creature substeps with Menace pruning, undo rollback, and closing-batch trigger observation.](img/28-combat-factorization.svg)

A decision exposes its `kind`, `topic`, `answerer` (CR 724.5), active constraints (`min`, `max`), and currently legal options. Compound choices are always factorized to prevent combinatorial blowups such as `7! = 5,040` permutations (`magezero-gnn-spec.md` `S6`):

- **Sets and targets (`Choose`):** One pick list (`select_object` + `DONE` / `finish_selection`) carrying plain `(min, max)` bytes clamped to the candidate count at pose time (CR 609.3). Per-object anonymous yes/no loops over sets (`CHOOSE_MAY` inside a candidate `FOR_EACH_OBJ`, `#3117`/`#3153`) are rejected at compile time (Slice 2c), while single optional choices use `choose_boolean`, `optional_cast`, and `optional_cost`.
- **Two combat factorizations over one core:**
  1. *Native flat extendable pair pick-lists* (`(creature, target)` + `DONE`), taking 1 step to declare 0 attackers/blockers with zero creature-order bias.
  2. *Exact per-creature sequential substeps* (for `SpellBench v2` `§4` and `MageZero`-style target heads), powered by `combat::can_skip(excluded)` and `combat::options_excluding(excluded)` over `BlockProblem`'s exact flow solver (Slice 3b). Skipping `B1` against a Menace attacker (`CR 702.111b`) prunes `(B2, A1)` cleanly without external clone heuristics.
- **Atomic declaration semantics:** Both declaration frames keep their CR 508.1a / 509.1a undo marks open for transaction rollback (Slice 3a, D6) and defer attack/block trigger observation to their closing batches (`CR 508.1m`, `CR 509.1i`, Slice 1 `216bee5da`).
- **Ordering and division:** Trigger ordering (`CR 603.3b`), scry/surveil (`CR 701.22`, `CR 701.25`), and combat damage division (`CR 510.1c`, `CR 702.19b`) pose small sequential picks (`O(k)` or `O(P)`), never full permutations or composition lists.

### `§2` Opt-in heuristic decisions

Every run declares an explicit **capability and heuristic profile** at session or environment reset so engine shortcuts never silently confound RL training or cross-engine evaluation. Suppressing raw `class::MANA` priority options under `autopay` avoids ~4× trajectory inflation while preserving full opt-out (`mana_mode = manual`, `CR 601.2g`).

<details>
<summary>Full numbers: heuristic profile modes, 6 rows</summary>

| Flag | Values | Meaning |
|---|---|---|
| `mana_mode` | `manual`, `canonical_autopay`, `engine_autopay` | `manual` exposes full `Topic::Mana` windows (CR 601.2g) and priority mana abilities; autopay modes suppress raw `class::MANA` priority options unless explicitly requested |
| `priority_pass` | `all`, `pass_only_elide` | `all` stops at every priority window (CR 117.3); `pass_only_elide` skips windows whose sole legal option is `PASS` |
| `elide_forced` | `false`, `true` | Automatically resolves single-option decisions (counting elisions in traces) |
| `combat_damage` | `manual`, `default_lethal` | `manual` exposes CR 510.1c / 702.19b damage division; `default_lethal` answers `DAMAGE` with `assign::default_amount` for stock SpellBench v2 parity |
| `seats` | `2..=8` | Table size; `n2` two-seat build (D30) for 2-player RL/SpellBench, `n4`/`n8` for Commander and multiplayer |
| `rules_pin` | `(cr_edition, card_pool_digest)` | Pins the Comprehensive Rules release and Oracle card-pool digest |

</details>

### `§3` Full functional game state

The engine exposes complete **rules semantics** without coupling to any single ML feature tensor, while keeping `gx-state`, `gx-view`, and `gx-core` free of strings and heap allocations:

1. **Runtime structured state (`SeatView` / `FullView`):** Exposes per-seat public stats, post-layer object characteristics (`CR 613`), and explicit relationships. `SeatView::extra` (`00cbe30f3`) provides zero-alloc `ObjectExtra`, `spill_counters`, `PosingContext`, `TurnHistory`, and known hidden objects; Slice 4 completes layer-6 dynamic grants and `CR 607` linked-ability values.
2. **Static card and ability semantics (out-of-band):** Runtime objects carry `(card_id, face)` mapped at the edge to `(Oracle ID, face, ability ordinal)`. Encoders join static printed ability/cost/effect templates or Oracle text once at startup.
3. **Closed history facts:** Watchers and turn history are exposed as a closed CR-defined `TurnHistory` struct (lands played, draws, spells cast, life gained/lost, deaths, damage taken, nonland entries), never engine-private watcher objects ([12 state blob](12-state-blob.md#decisions)).

### `§4` SpellBench support

SpellBench v2 support uses a clean-room edge adapter over `gx-core` and `gx-encode` (built on the `n2` layout of [D30](00-decisions.md)) speaking NDJSON over stdio (`hello`, `validate_deck`, `reset`, `step`):

- **Decision mapping:** Uses the 21-row SpellBench v2 question-group mapping in [27 decision API](27-decision-api.md#the-single-question-view), backed by exact `combat::can_skip` + `combat::options_excluding` (removing the 32-node clone budget needed by whole-form engines).
- **Explicit capability negotiation:** Honors stock 2-seat (`p0`, `p1`) auto-damage defaults for leaderboard parity while exposing opt-in capability flags for `manual_combat_damage` (`§2`), `manual` mana windows, and `seats > 2`. Unsupported cards or mechanics return a structured `unsupported:<kind>` refusal.

### `§5` Search support

Search support is native to gaussian's `Copy` store architecture ([00 overview](00-overview.md#the-store)):

- **Non-mutating forks:** `store` and `derived` are flat, pointer-free `Copy` buffers (<= 128 KB at 4 seats, D17). `gx-search::fork` clones live regions without touching caller-owned `Scratch` (D2).
- **Reversible transitions:** Journal undo marks (D6) roll back partial casts, payments, and combat declarations in place without copying buffers.
- **Explicit codec state:** Combat stepping carries only a `u64` excluded-slot mask, allowing MCTS, IS-MCTS, PIMC, and minimax to fork at any substep with zero hidden side tables.

### `§6` Legality validation

Rules correctness follows gaussian's three-tier proof hierarchy ([compliance](../compliance.md)):

1. **CR ledger & mutation testing:** Every CR id has one home in `docs/rules/`, proved by scenarios under `scenarios/` whose mutants fail on `[expect]` facts.
2. **Cross-engine lockstep:** Canonical traces (`gx-oracle::canon`) and L0 state-blob diffs (`gx-blob`) compare engines and classify every divergence into *question shape*, *capability gap*, or *rules disagreement* before editing engine code ([26 policies](26-policies.md#classify-every-difference-first)).
3. **Engine-neutral compliance corpus:** `gx-vizier` runs external expected-outcome suites with `checkpoint` and `assert_replay`, counting unsupported cards honestly in the denominator.

### `§7` GPU-accelerated RL pipelines

To overlap Rust simulation with Python/GPU evaluation, the pipeline exposes **asynchronous, pipelined multi-game batching**:

- **Double-buffered collection:** Workers partition concurrent game slots into two async banks (ping-pong) so Rust stepping overlaps with batched GPU RPCs over binary UDS framing, eliminating per-step JSON/Python stalls.
- **Batched search inference:** Cross-game lockstep leaf batching and within-game virtual-loss leaf batching keep batch utilization high during IS-MCTS rollouts.
- **Model neutrality:** `gx-encode` serves both GPU-batched Entity Graph Transformers and bit-exact CPU `i8` networks (`gx-infer`) over one interface.

### `§8` Persistent game-state recording

Gaussian separates archival replay tapes from materialized training shards so offline datasets never lock to one encoder schema:

1. **Archival replay & search tape (`gxgame/1` + search stats):** Stores deck digests, card pool/rules pins, explicit random-result tape (`§9`), chosen actions, terminal outcomes, and optional per-decision search statistics (visit counts, root values, Q-values).
2. **Materialized training shard (`gxtrain/1` or entity-graph shard):** Stores pre-encoded states, legal candidate lists, action/value targets, and schema hash ([22 encoders](22-encoders.md#schema-and-hash)) for offline inspection and GPU training without re-running the engine.

### `§9` Deterministic gameplay

Determinism operates at both single-engine and cross-engine levels:

- **Single-engine reproducibility:** Identical setup, `ChanceSource::Rng` seed, and decision sequence produce byte-identical event logs, hashes, and outcomes; policy randomness uses pure `gx_policy::draw(cx, salt, bound)` ([seeding](../seeding.md)).
- **Cross-engine reproducibility (`§6`):** Every `Shuffle` order (`CR 701.24a`) and random `Chance` outcome (`CR 705.1`, `CR 706.1`) records into `ChanceSource::Tape` so engines in Java, Go, or Rust replay identical outcomes ([12 state blob](12-state-blob.md#decisions)).

![Entity identity and visibility lifecycle across CR 400.7 zone moves, shuffles, per-viewer handles, gx-encode permutation invariance proof, and edge belief tracking into Redeal.](img/28-identity-visibility.svg)

### `§10` Stable entity identifiers and references

Store slots and global physical-card UUIDs leak hidden identities across shuffles and zone changes, conflicting with `§11`. Gaussian scopes stability strictly to **CR 400.7 object lifetimes per viewer**:

- **Core primitive:** `gx-state` increments a slot's `incarnation` on every `ZoneMove` (D5).
- **Edge handle layer:** Each viewer maintains a per-game secret `K_v` and exposes `handle = H(K_v, slot, incarnation)` only when `seat_view::sees` holds.
- **Guarantees:** Permanents on the battlefield, spells on the stack, and cards in the viewer's own hand keep stable IDs across turns for GNN edges and subgraph caching; any zone change or hidden-zone `Shuffle` rotates the handle to an unlinkable ID.

### `§11` Configurable information visibility

Visibility is enforced by Rust's type system and verified by randomized permutation tests:

- **Perfect information:** `FullView` / `HiddenEncoder` exposes all zones (including ordered libraries and all hands); live tables (`gx-server`, parity, SpellBench) refuse hidden encoders at compile or registration time.
- **Player-perspective observation:** `SeatView` / `SeatEncoder` exposes only public zones, the viewer's hand, revealed cards (`known` mask), public face-down characteristics (`CR 708.2`, `CR 708.5`, `CR 400.2`), and hidden zone counts. `gx-encode::kit::check_seat` permutes hidden cards and fails if a single output byte changes.
- **Determinization & belief tracking:** `gx-search` constructs `SeatRoot` from the masked view and samples consistent worlds via `Redeal::world_of`. Cross-turn observation memory lives in an edge-side belief tracker fed as pin constraints into `Redeal::world_of`, never inside the 128 KB store (D1).

## Alignment with `magezero-gnn-spec.md`

The [MageZero GNN Spec](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/magezero-gnn-spec.md) (`§1`–`§5`, `S2`, `S5`–`S7`) acts as a **first-class reference encoder and model** over this interface rather than a mandatory core dependency.

<details>
<summary>Full numbers: alignment with magezero-gnn-spec.md, 7 rows</summary>

| Spec area | Reference design (`magezero-gnn-spec.md`) | gaussian interface stance |
|---|---|---|
| Entity bag & pointer edges (`§1`, `§5.2`) | Drop zone/player containment trees; keep pointer edges (`ability -> source`, `blocker -> attacker`, `candidate -> source`, `stack -> target`, `attachment`) | Supported directly by `SeatView` + `extra` + edge template table; preserves subgraph-hash cacheability |
| Multi-edges (`§2.1`) | Spec notes one edge per ordered pair (later label overwrites) | Preserve **multi-edges** (e.g., `owner` + `controller`, `attached` + `CandidateChoice`) so simultaneous MTG relations are never silently dropped |
| Actions as nodes & legal-only loss (`§1`, `§3`, `S5`) | Priority/choice/amount on `ABILITY` nodes; targets/combat on entity nodes; yes/no on `CLS` | Supported via factorized pick-lists + `combat::can_skip`/`options_excluding`; keeps `CHOOSE_NAME`/large `X` bounded |
| Value head (`§1`, `§3`, `S5`) | Antisymmetric `tanh(s_own - s_opp)` over two unnamed `PLAYER` tokens | Exact match for `n2` two-seat games; generalize to per-`PLAYER`-token win-share / expected-placement heads for `n4`/`n8` Commander |
| Hashed leaves & vocabulary (`§2.1`, `§3`, `S6`) | Hashed text leaves; unseen leaves (`<= 10` states) dropped | Join static text/mechanics via `(Oracle ID, face, ability ordinal)` so cross-engine weights share a canonical leaf vocabulary; keep structured features for zero-shot cards |
| Training & evaluation discipline (`§4`, `S5`, `S6`) | Small init `N(0, 0.02^2)`, scalar `val / 20`, masked player names, leaf dropout, no logit cap, per-kind validation splits | Adopted directly in gaussian's entity-RL trainer; report attack, block, and stack losses separately |
| Compute regime (`§5.4`, `S5`) | 2.1M-param GPU-batched GNN (`~3.6 ms` cached CPU) | Keep interface neutral so GPU-batched Entity GNNs and fast `i8` CPU `gx-infer` models both run natively |

</details>

## Proposed amendments to the working-group standard

Before freezing `engine-standard-proposal.md` across multiple engines, gaussian recommends six clarifications across `§1`, `§2`/`§4`, `§3`, `§7`, `§8`/`§9`, and `§10`/`§11`.

<details>
<summary>Full numbers: proposed amendments to engine-standard-proposal.md, 6 rows</summary>

| Section | Issue in current draft | Proposed amendment |
|---|---|---|
| `§1` | Implicitly favors per-creature sequential combat without addressing coupled-requirement dead ends or substep order | Require **extendable** substeps (or atomic rollback), specify canonical substep ordering, require factorized trigger-order/scry/division, and explicitly allow both flat extendable pair pick-lists and per-creature sequences |
| `§2` & `§4` | Stock SpellBench v2 hardcodes 2 seats and host-assigned combat damage (conflicting with `§2` / CR 510.1c) | Add an explicit capability/mode profile (`seats: 2..N`, `mana_mode`, `combat_damage`, `elide_forced`, `rules_pin`, `unsupported` reason codes) and extend SpellBench past 2 seats |
| `§3` | Asks engines for runtime ability/cost/effect text and card-specific watchers (XMage-shaped) | Standardize `(Oracle ID, face, ability ordinal)` + derived characteristics + closed CR history facts; join static text out-of-band |
| `§7` | Names synchronous GPU batching only | Broaden to async/pipelined multi-game and virtual-loss MCTS leaf batching |
| `§8` & `§9` | Seeded determinism alone cannot replay across Java/Go/Rust engines (`§6`); conflates replay tapes with encoded snapshots | Add explicit random-result tapes (`Shuffle` order + `Chance` outcomes) to `§9` and distinguish archival replay tapes from materialized training shards in `§8` |
| `§10` & `§11` | "Relevant lifetime" is undefined and risks leaking hidden cards across shuffles/bounces | Define entity ID lifetime as **CR 400.7 within-zone per-viewer visibility**, rotated on hidden-zone moves/shuffles, verified by a hidden-info permutation test |

</details>

## Delivery roadmap

![Two-phase standalone PR dependency graph from Slice 1 (216bee5da) and SeatView::extra (00cbe30f3) through Slices 2a–2c, 3a–3b, Slice 4, and Phase 2 SpellBench v2, GPU batching, and gx-log search stats.](img/28-delivery-roadmap.svg)

Every unit lands as a standalone pull request under the 750-line cap (`CONTRIBUTING.md`), touching zero protected paths (no `owner-ok` required).

<details>
<summary>Full numbers: standalone delivery slices, 8 rows</summary>

| Slice | Proposal sections | Scope | State |
|---|---|---|---|
| 1 | `§1` | `DeclareBlocker` closing-batch observation (CR 509.1i, 509.2a, 509.3) + 4-seat scenario + `BlockTriggerPerBlocker` mutant | Built (`cr-509-blocker-batch-gx-c4b2`, `216bee5da`) |
| 2a | `§1` | Explicit 32-bit `(seat, min, max, mode)` on `CHOOSE_OBJS` & `CHOOSE_HAND`; candidate clamping (CR 609.3); `choose::bounds()` | Scoped (~450–500 lines) |
| 2b | `§1`, `§4` | Expose `min`/`max` on `gx-server` wire `decision` + re-bless `wire.txt` golden | Scoped (~100–130 lines) |
| 2c | `§1` | Compile-time refusal of `CHOOSE_MAY` inside non-`EVENT_GROUP` `FOR_EACH_OBJ` + census test | Scoped (~120–160 lines) |
| 3a | `§1`, `§5` | Always open 508.1a / 509.1a combat undo marks (fast-pathing `!has_combat_checks()` past `pc::TOTAL`) | Scoped (~120–160 lines) |
| 3b | `§1`, `§4`, `§5` | Exact `combat::can_skip` + `combat::options_excluding` (`skip_mask: u64`) + `MaxBlockers` cap in `BlockProblem` + exhaustive DFS test | Scoped (~280–360 lines) |
| 4 | `§2`, `§3`, `§10`, `§11` | Clean `autopay` `class::MANA` suppression; layer-6 grants + CR 607 links (`SeatView::extra` on `main` at `00cbe30f3`); CR 400.7 per-viewer handles + belief-pin `Redeal` | Planned |
| 5 | `§4`, `§7`, `§8` | Clean-room `SpellBench v2` NDJSON engine codec (`n2` layout, D30); promote async UDS GPU batcher; `gx-log` search-stats exporter | Planned |

</details>

## Cost, allocation and verification

- **Core crates (`gx-state`, `gx-view`, `gx-core`, `gx-prog`):** Zero allocation, `#![no_std]`, `#![forbid(unsafe_code)]`. `combat::can_skip` and `combat::options_excluding` run on fixed stack arrays (`u64` masks, `Scratch` flow buffers) with zero hot-path cost when `excluded` is empty, passing `tools/gate.sh --group bench` (`<= +0.1%` drift).
- **Edge crates (`gx-encode`, `gx-server`, `gx-log`, `gx-search`, SpellBench adapter):** `SeatView` reads remain zero-alloc (checked under `gx_alloc::check::arm()`); transport buffers, template tables, and handle maps sit inside signed-off `alloc_scope!` entries.
- **Conformance checks:** Every encoder and adapter passes `gx-encode::kit` (determinism, schema bounds, hot-path zero-alloc, hidden-info permutation invariance) and replay hash-chain verification.

## References

- Will Wroble, [MTG Engine Standard for Reinforcement Learning](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/engine-standard-proposal.md) (`34de896779`, sections `§1` to `§11`).
- Will Wroble, [MageZero GNN: architecture and encoder spec](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/magezero-gnn-spec.md) (`34de896779`, sections `§1` to `§5`, `S1` to `S8`).
- gorge [SpellBench v2](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/docs/site/api/spellbench-v2.md#L633) (`28d54c578e`).
- gaussian design docs: [12 state blob](12-state-blob.md), [17 wire protocol](17-wire-protocol.md), [22 encoders](22-encoders.md), [26 policies](26-policies.md), [27 decision API](27-decision-api.md), and [interfaces compared](../blog/19-engine-interface-differences.md).
