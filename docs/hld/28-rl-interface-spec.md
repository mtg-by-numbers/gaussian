# RL Engine Interface Specification

**Status: implemented (all code compliance seams `§1`–`§11` and clean-room SpellBench v2 landed; external cross-engine operational runs under `§6` remain pending).** This specification defines how gaussian exposes decisions, redacted state, entity identity, search, replay, and batched evaluation without compromising its `no_std`, allocation-free core. Every requirement maps explicitly to sections `§1` through `§11` of the [MTG Engine Standard for Reinforcement Learning](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/engine-standard-proposal.md) and the companion [MageZero GNN Spec](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/magezero-gnn-spec.md).

Terms: [glossary](../glossary.md). Decisions [D1 to D31](00-decisions.md) win where any page disagrees. This page builds directly on [22 encoders](22-encoders.md), [26 policies](26-policies.md), and [27 decision API](27-decision-api.md).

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

![Compliance board for MageZero standard sections §1 through §11 showing 10 Built sections, 1 Partial (Ops) section (§6), landed modules and PRs, and proposed working-group amendments.](img/28-compliance-map.svg)

Every section (`§1`–`§11`) of the [engine standard proposal](https://github.com/WillWroble/MageZero/blob/34de896779b0a610b79df1404dd04be4bda0b0ba/docs/engine-standard-proposal.md) maps to an explicit gaussian seam: ten sections (`§1`–`§5`, `§7`–`§11`) are **Built** in code, while `§6` is **Partial (Ops)** because verification infrastructure is built and external quarantine-box non-family runs remain operational. Six sections carry targeted working-group amendment proposals before cross-engine freeze.

<details>
<summary>Full numbers: compliance matrix §1 to §11, 11 rows</summary>

| Proposal section | Requirement | gaussian contract | Status | Landed PRs / tracking |
|---|---|---|---|---|
| `§1` Factorized decision interface | Reusable small decision kinds; factorized combat, sets, and ordering | Closing-batch `DeclareBlocker` (`CR 509.1i`, `509.2a`, `509.3`, `702.25a`); 32-bit `(seat, min, max, mode)` + CR 609.3 clamping (`choose::bounds`, wire `min`/`max`); compile-time refusal of `Opcode::ChooseMay` in non-`EVENT_GROUP` `FOR_EACH_OBJ`; always-open CR 508.1a / 509.1a undo marks (`CALLER_OVER_MARK`); exact `combat::{can_skip, options_excluding, set_slot, has_slot}` (`skip_mask: u64`, `MaxBlockers` `a_cap`) | Built | `#5354`, `#5367`, `#5368`, `#5372`, `#5375`, `#5389` |
| `§2` Opt-in heuristic decisions | Manual mana, priority, and micro-decisions optional; forced actions elidable | `gx_policy::mode::PlayMode` (`MANUAL`, `RL_AUTOPAY`, `SPELLBENCH_V2`), `filter_codes`, `auto_decision`, `ElideCounts` | Built | `#5364` |
| `§3` Full functional game state | Derived properties, abilities, counters, relations, static semantics | Zero-alloc `SeatView` + `SeatView::extra` (`granted_routines`, `granted_protections`, `continuous_effects`, `ce_locked_targets`, `chosen_marks`, `linked_objects`, `object_marks`) + `gx_encode::templates` (`CardTemplates`, `hash_feature`, `TemplateKind`, `build_granted_routine`, `SeatView::templates_of`) | Built | `00cbe30f3`, `#5370`, `#5371` |
| `§4` SpellBench support | Standardized cross-engine agent evaluation | Clean-room `gx-server::spellbench` (`Session<P>` on `n2`, redacted `SeatView` + `ViewerHandles`, 21-row decision codec + `PlayMode::SPELLBENCH_V2`, exact `spellbench::combat`, `spellbench::proto` NDJSON) + `gx-spellbench` CLI binary | Built | `#5386`, `#5397`, `#5400` |
| `§5` Search support | Non-mutating branching, cheap copy or reversible transitions | Flat `Copy` store + `derived` fork (`gx-search::fork`), always-open D6 undo marks (`CALLER_OVER_MARK`), `Scratch`, `SeatRoot`, structured `(min, max)` bounds, exact zero-alloc `combat::{can_skip, options_excluding}` | Built | `#5367`, `#5368`, `#5372`, `#5375`, `#5389`, `#5400` |
| `§6` Legality validation | Cross-engine validation resolved against the CR with regression tests | Code infra built (`gx-scenario` CR ledger + mutants, `gx-oracle::canon`, `gx-vizier`, `gx-known`, `gx-spellbench`); external quarantine-box non-family runs (`Forge`/`XMage` P5, `cantrip-rs` P6) remain operational | Partial (Ops) | Infra built; ops runs pending |
| `§7` GPU-accelerated RL pipelines | Batched GPU policy/value inference across concurrent games or search | `gx_infer::batch` binary framing (`Dtype`, `ArraySlice`, `FrameMeta`, `write_frame`/`read_frame`), async coalescing `UdsBatchClient`, `LocalBatchAdapter`; `gx_search::batched` coroutine leaf-batched N-seat max-N IS-MCTS with virtual loss and belief pins | Built | `#5377`, `#5379` |
| `§8` Persistent game-state recording | Offline-inspectable trajectories with candidates, choices, outcomes, search stats | Archival `gxgame/1` replay tapes, materialized `gxtrain/1` shards, and `gx_log::train::search` (`gxsearch/1` search-stats format) | Built | `#5361` |
| `§9` Deterministic gameplay | Same initial state, seed, and decisions yield identical games | `Xoshiro256` (`ChanceSource::Rng`) + pure `gx_policy::draw` within engine; `ChanceSource::Tape` for cross-engine replay; `gx-blob` & `gx-alloc` | Built | Complete |
| `§10` Stable entity identifiers | Consistent intra-state references and cross-step tracking | `gx_encode::view::ViewerHandles`: CR 400.7-scoped per-viewer handles over `(slot, incarnation)` minted on visibility, rotated on move/shuffle | Built | `#5359` |
| `§11` Configurable visibility | Perfect info, player-perspective masked view, consistent hidden-info sampling | `FullView` vs type-enforced `SeatView` + `gx-encode::kit` permutation proofs + `gx_search::determinise::{ObservationMemory, BeliefPins}` and `Redeal::world_of_pinned` | Built | `#5359` |

</details>

## Contract by proposal section

### `§1` Factorized decision interface

![Combat factorization comparison between native extendable pair pick-lists and exact sequential per-creature substeps with Menace pruning, undo rollback, and closing-batch trigger observation.](img/28-combat-factorization.svg)

A decision exposes its `kind`, `topic`, `answerer` (CR 724.5), active constraints (`min`, `max`), and currently legal options. Compound choices are always factorized to prevent combinatorial blowups such as `7! = 5,040` permutations (`magezero-gnn-spec.md` `S6`):

- **Sets and targets (`Choose`):** One pick list (`select_object` + `DONE` / `finish_selection`) carrying explicit 32-bit `(seat, min, max, mode)` operands on `CHOOSE_OBJS`/`CHOOSE_HAND`, clamped to the candidate count at pose time (`CR 609.3`), read via `choose::bounds()` (`#5368`) and surfaced as `"min"`/`"max"` on `gx-server`'s wire `decision` (`#5372`). Per-object anonymous yes/no loops over sets (`Opcode::ChooseMay` inside non-`EVENT_GROUP` `FOR_EACH_OBJ` loops) are rejected at compile time in `gx-compile/src/routine/validate.rs` (`#5375`), while single optional choices use `choose_boolean`, `optional_cast`, and `optional_cost`.
- **Two combat factorizations over one core:**
  1. *Native flat extendable pair pick-lists* (`(creature, target)` + `DONE`), taking 1 step to declare 0 attackers/blockers with zero creature-order bias.
  2. *Exact per-creature sequential substeps* (for `SpellBench v2` `§4` and `MageZero`-style target heads), powered by `BlockProblem`'s `skip_mask: u64`, `MaxBlockers` `a_cap`, and the public zero-alloc `combat::{can_skip, options_excluding, set_slot, has_slot}` API in `gx-core/src/control/combat/{solver,exclude}.rs` (`#5389`). Skipping `B1` against a Menace attacker (`CR 702.111b`) prunes `(B2, A1)` cleanly without external clone heuristics.
- **Atomic declaration semantics:** Both declaration frames keep their CR 508.1a / 509.1a undo marks open for transaction rollback with `CALLER_OVER_MARK` deferred game-mark closing for `Child::Mark` over mid-combat roots (`#5367`, D6), and defer attack/block trigger observation to their closing batches (`CR 508.1m`, `CR 509.1i`, `CR 509.2a`, `CR 509.3`, `CR 702.25a`, `#5354`).
- **Ordering and division:** Trigger ordering (`CR 603.3b`), scry/surveil (`CR 701.22`, `CR 701.25`), and combat damage division (`CR 510.1c`, `CR 702.19b`) pose small sequential picks (`O(k)` or `O(P)`), never full permutations or composition lists.

### `§2` Opt-in heuristic decisions

Every run declares an explicit **capability and heuristic profile** via `gx_policy::mode::PlayMode` (`MANUAL`, `RL_AUTOPAY`, `SPELLBENCH_V2`) with `filter_codes`, `auto_decision`, and `ElideCounts` (`#5364`) so engine shortcuts never silently confound RL training or cross-engine evaluation. Suppressing raw `class::MANA` priority options under `autopay` avoids ~4× trajectory inflation while preserving full opt-out (`mana_mode = manual`, `CR 601.2g`).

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

1. **Runtime structured state (`SeatView` / `FullView`):** Exposes per-seat public stats, post-layer object characteristics (`CR 613`), and explicit relationships. `SeatView::extra` (`00cbe30f3`) and `SeatView` completeness (`#5371`) provide zero-alloc `ObjectExtra` fields, `spill_counters`, `PosingContext`, `TurnHistory`, known hidden objects, `granted_routines`, `granted_protections`, `continuous_effects`, `ce_locked_targets`, `chosen_marks`, `linked_objects` (`CR 607`), and `object_marks`.
2. **Static card and ability semantics (out-of-band):** Runtime objects carry `(card_id, face)` mapped at the edge to `(Oracle ID, face, ability ordinal)`. `gx_encode::templates` (`CardTemplates`, `hash_feature`, `TemplateKind`, `build_granted_routine`, `SeatView::templates_of`, `#5370`) joins static printed and granted ability/cost/effect templates outside the hot-path store.
3. **Closed history facts:** Watchers and turn history are exposed as a closed CR-defined `TurnHistory` struct (lands played, draws, spells cast, life gained/lost, deaths, damage taken, nonland entries), never engine-private watcher objects ([12 state blob](12-state-blob.md#decisions)).

### `§4` SpellBench support

SpellBench v2 support is implemented as a clean-room edge adapter in `gx-server::spellbench` over `gx-core`, `gx-encode`, and `gx-policy` (built on the `n2` layout of [D30](00-decisions.md)) and exposed via the `gx-spellbench` CLI binary (`crates/gx-server/src/bin/gx-spellbench.rs`):

- **Session, state & decision codec (`#5386`):** `gx-server::spellbench::Session<P>` runs two-seat `n2` games with redacted `SeatView` + `ViewerHandles` state serialization, the 21-row SpellBench v2 question-group mapping in [27 decision API](27-decision-api.md#the-single-question-view), and `PlayMode::SPELLBENCH_V2` elision.
- **Exact sequential combat (`#5400`):** `gx-server::spellbench::combat` drives per-creature `declare_attack` / `declare_block` substeps directly over `combat::can_skip` and `combat::options_excluding` (`#5389`), with zero Menace/Lure/MaxBlockers fallback or clone-budget heuristics.
- **NDJSON stdio protocol & CLI (`#5397`):** `gx-server::spellbench::proto` handles `hello`, `validate_deck`, `reset`, `step`, and `concede` over stdin/stdout NDJSON, honoring stock 2-seat (`p0`, `p1`) defaults while exposing explicit mode/capability flags and returning structured refusal errors for unsupported cards.

```bash
# Run the SpellBench v2 NDJSON server (Cargo or Bazel)
cargo run -p gx-server --bin gx-spellbench
bazelisk run //crates/gx-server:gx-spellbench
```

```json
{"cmd":"hello","id":1}
{"cmd":"reset","decks":[[{"name":"Forest","count":20},{"name":"Grizzly Bears","count":40}],[{"name":"Forest","count":20},{"name":"Grizzly Bears","count":40}]],"seed":42,"mode":"spellbench_v2"}
{"cmd":"step","action":0}
```

The agent role (`gx-sbagent`, `gx-server::shadow`) answers each `choose` by staging the observation into an `n4::Store` and mapping the candidates both ways. Each time it stages a board, under that stage's seed, it redeals the cards it cannot see (`shadow::stage`, `shadow::redeal::plan_seat_redeal`; on by default, `--no-belief-redeal` keeps the older uniform redeal):

- **Library positions:** a known library card is pinned at its index from the top or the bottom; a known card with no position (one a search found) is scattered over the free unpinned slots; tokens and copies of spells are never taken out of the deck that is left (`#6146`).
- **Public history:** when the environment does not mark known cards (`engine_profile.observation.known_cards`), `shadow::belief::BeliefState` follows the opponent's hand and library positions through `x_public_history_v1` events, once per seat step, and the redeal reads them (`#6172`).
- **Hidden decklist:** with no `start.opponent_deck`, the opponent's list is drawn from a posterior over the decks of a `--deck-catalog` file (integer hypergeometric scores of the cards seen), else built from the cards seen (`BeliefState::infer_opp_deck`, `#6178`).
- **Mana bridge:** `ShadowConfig::manual_mana_bridge` (on by default) activates the mana abilities the environment's autopay leaves out: before an `{X}` spell, so the whole budget is offered, and on a pass when doing so makes a spell in hand castable (`#6142`).

The staged base is the program's card (printed size, counters, attachments, statics); what the observation states beyond it is staged as a resolved effect, never as a new base (`shadow::observed`, `#6640`). A battlefield permanent of a known card whose observed power and toughness differ from `chars` gets an until-end-of-turn layer-7c change of the difference, so cleanup ends a pump the wire shows and a fork keeps it. Every face-up battlefield permanent, sized or not, gets an until-end-of-turn layer-6 grant of each observed keyword `chars` lacks (flying through wither) and an until-end-of-turn removal of each it has that the wire leaves out (flying through protection); a keyword change no routine can stage (ward with its cost, protection with its quality) is counted in `observed_unstaged`. A card the program does not know is a stub with no known base: every stubbed card keeps its observed size as its base, the difference from `chars` folded into a stub of its own, so a static or an attachment the stub already reflects is not counted twice after cleanup. The one exception is a token copy of a known card (an embalmed or eternalized token): it takes its base size from the card, and a difference over that is an until-end-of-turn change.

**Our own shields.** The wire lists no prevention shield. When our agent answers "choose a colour" for a card that shields against that colour, the session keeps the turn, the card and the colour, and every later board of that turn is staged with the body row the engine's own resolution leaves (`shadow::shields`, CR 615.1); the next turn drops it. An opponent's shield stays unknown.

**Observation fidelity (R-OBS-1).** `shadow::fidelity::check` reads the staged state back through the viewer's `SeatView` and compares it with the observation field by field: life, poison, energy, hand, library, graveyard, exile, battlefield and stack sizes, mana pool, and each permanent's presence, tapped, face-down, phased-out, token, attacking, controller, damage, attachment, counters, colours, types, power, toughness and keywords (the evergreen ones the wire lists). Each mismatch names the field and the object. `gx-server`'s `shadow_obs_fidelity` tests run it over synthetic observations in CI; its ignored `replay_wire_captures` replays SpellBench v2 captures (`SHADOW_CAPTURES`, colon-separated paths). The wire states no prevention shields or effect durations, so neither is checked (`#6640`).

The choice evaluators (`shadow::choice_eval`) read library and stack lists top first, as `gx-state::zone::segment` holds them (`#6142`, `#6173`).

With `--policy search` the agent answers a priority or combat decision with a tree search (`shadow::search::SearchDecider`). `--determinizations N` stages N independent redeals of the hidden cards (`shadow::multidet`): each world gets an equal share of `--sims` (never below `--min-sims`) and of the decision's time budget, and the visits and visit-weighted values of every root candidate are summed across worlds; a combat plan uses at most four worlds. The decider keeps one `ReusePool` of search buffers across decisions. The other knobs are off or left at the search crate's default until the command line gives them: `--hold-world` (one world per search, dealt once, with a node cache), `--tt` (a transposition table), `--urgency`, `--cpuct`, `--fpu`, `--cand-order`, `--leaf-mode`, `--net-weight`, `--prior`, `--no-stop-early` and `--no-choice-search`.

### `§5` Search support

Search support is native to gaussian's `Copy` store architecture ([00 overview](00-overview.md#the-store)) and completed across `#5367`, `#5368`, `#5372`, `#5375`, `#5389`, and `#5400`:

- **Non-mutating forks:** `store` and `derived` are flat, pointer-free `Copy` buffers (<= 128 KB at 4 seats, D17). `gx-search::fork` clones live regions without touching caller-owned `Scratch` (D2).
- **Reversible transitions:** Always-open CR 508.1a / 509.1a journal undo marks (`CALLER_OVER_MARK`, `#5367`, D6) roll back partial casts, payments, and combat declarations in place without copying buffers.
- **Explicit codec state:** Combat stepping (`#5389`, `#5400`) carries only a `u64` excluded-slot mask (`skip_mask`), while structured choices carry explicit `(min, max)` bounds (`#5368`, `#5372`), allowing MCTS, IS-MCTS, PIMC, and minimax to fork at any substep with zero hidden side tables.

### `§6` Legality validation

Rules correctness follows gaussian's three-tier proof hierarchy ([compliance](../compliance.md)). All in-repo verification infrastructure (`gx-scenario`, `gx-oracle`, `gx-vizier`, `gx-known`, `gx-spellbench`) is **Built**; running external quarantine-box non-family lockstep campaigns (`Forge`/`XMage` P5 or `cantrip-rs` P6) remains an operational step outside repo code (**Partial (Ops)**):

1. **CR ledger & mutation testing:** Every CR id has one home in `docs/rules/`, proved by scenarios under `scenarios/` whose mutants fail on `[expect]` facts.
2. **Cross-engine lockstep:** Canonical traces (`gx-oracle::canon`), `gx-known`, and L0 state-blob diffs (`gx-blob`) compare engines and classify every divergence into *question shape*, *capability gap*, or *rules disagreement* before editing engine code ([26 policies](26-policies.md#classify-every-difference-first)).
3. **Engine-neutral compliance corpus:** `gx-vizier` and `gx-spellbench` run external expected-outcome suites with `checkpoint` and `assert_replay`, counting unsupported cards honestly in the denominator.

### `§7` GPU-accelerated RL pipelines

To overlap Rust simulation with Python/GPU evaluation, the pipeline ships **asynchronous, pipelined multi-game batching** and **batched coroutine search**:

- **Framework-agnostic binary framing & async UDS batcher (`#5379`):** `gx_infer::batch` provides zero-JSON binary framing (`Dtype`, `ArraySlice`, `FrameMeta`, `write_frame`/`read_frame`), an async coalescing `UdsBatchClient`, and `LocalBatchAdapter` so Rust stepping overlaps with batched GPU RPCs.
- **Batched coroutine search (`#5377`):** `gx_search::batched` runs transport-agnostic coroutine leaf-batched N-seat max-N IS-MCTS with virtual loss and belief pins, keeping GPU batch utilization high across concurrent rollouts.
- **Model neutrality:** `gx-encode` serves both GPU-batched Entity Graph Transformers and bit-exact CPU `i8` networks (`gx-infer`) over one interface.

### `§8` Persistent game-state recording

Gaussian separates archival replay tapes, search-stats logs, and materialized training shards so offline datasets never lock to one encoder schema:

1. **Archival replay & search-stats tapes (`gxgame/1` + `gxsearch/1`, `#5361`):** Stores deck digests, card pool/rules pins, explicit random-result tape (`§9`), chosen actions, terminal outcomes, and per-decision search statistics (visit counts, root values, Q-values) via `gx_log::train::search` (`gxsearch/1`).
2. **Materialized training shard (`gxtrain/1` or entity-graph shard):** Stores pre-encoded states, legal candidate lists, action/value targets, and schema hash ([22 encoders](22-encoders.md#schema-and-hash)) for offline inspection and GPU training without re-running the engine.

### `§9` Deterministic gameplay

Determinism operates at both single-engine and cross-engine levels (`Xoshiro256`, `gx-blob`, `gx-alloc`):

- **Single-engine reproducibility:** Identical setup, `ChanceSource::Rng` (`Xoshiro256`) seed, and decision sequence produce byte-identical event logs, hashes, and outcomes; policy randomness uses pure `gx_policy::draw(cx, salt, bound)` ([seeding](../seeding.md)).
- **Cross-engine reproducibility (`§6`):** Every `Shuffle` order (`CR 701.24a`) and random `Chance` outcome (`CR 705.1`, `CR 706.1`) records into `ChanceSource::Tape` so engines in Java, Go, or Rust replay identical outcomes ([12 state blob](12-state-blob.md#decisions)).

![Entity identity and visibility lifecycle across CR 400.7 zone moves, shuffles, per-viewer handles, gx-encode permutation invariance proof, and edge belief tracking into Redeal.](img/28-identity-visibility.svg)

### `§10` Stable entity identifiers and references

Store slots and global physical-card UUIDs leak hidden identities across shuffles and zone changes, conflicting with `§11`. Gaussian scopes stability strictly to **CR 400.7 object lifetimes per viewer** (`#5359`):

- **Core primitive:** `gx-state` increments a slot's `incarnation` on every `ZoneMove` (D5).
- **Edge handle layer:** `gx_encode::view::ViewerHandles` (`#5359`) maintains a per-game secret `K_v` per viewer and exposes `handle = H(K_v, slot, incarnation)` only when `seat_view::sees` holds.
- **Guarantees:** Permanents on the battlefield, spells on the stack, and cards in the viewer's own hand keep stable IDs across turns for GNN edges and subgraph caching; any zone change or hidden-zone `Shuffle` rotates the handle to an unlinkable ID.

### `§11` Configurable information visibility

Visibility is enforced by Rust's type system and verified by randomized permutation tests:

- **Perfect information:** `FullView` / `HiddenEncoder` exposes all zones (including ordered libraries and all hands); live tables (`gx-server`, parity, SpellBench) refuse hidden encoders at compile or registration time.
- **Player-perspective observation:** `SeatView` / `SeatEncoder` exposes only public zones, the viewer's hand, revealed cards (`known` mask), public face-down characteristics (`CR 708.2`, `CR 708.5`, `CR 400.2`), and hidden zone counts. `gx-encode::kit::check_seat` permutes hidden cards and fails if a single output byte changes.
- **Determinization & belief tracking (`#5359`):** `gx-search` constructs `SeatRoot` from the masked view and feeds edge-side `gx_search::determinise::{ObservationMemory, BeliefPins}` into `Redeal::world_of_pinned`, keeping cross-turn belief state strictly outside the 128 KB store (D1).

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

![Two-phase standalone PR delivery graph showing all Phase 1 core/edge slices and Phase 2 SpellBench v2, GPU batching, batched IS-MCTS, and gxsearch/1 stats landed.](img/28-delivery-roadmap.svg)

Every code slice landed as a standalone pull request under the 750-line cap (`CONTRIBUTING.md`), touching zero protected paths (no `owner-ok` required).

<details>
<summary>Full numbers: standalone delivery slices, 10 rows</summary>

| Slice | Proposal sections | Scope | State |
|---|---|---|---|
| 1 | `§1` | `DeclareBlocker` closing-batch observation (`CR 509.1i`, `509.2a`, `509.3`, `702.25a`) + 4-seat scenario + `BlockTriggerPerBlocker` mutant | Built (`#5354`, `216bee5da`) |
| 2a | `§1`, `§5` | Explicit 32-bit `(seat, min, max, mode)` on `CHOOSE_OBJS` & `CHOOSE_HAND`; candidate clamping (`CR 609.3`); `choose::bounds()` | Built (`#5368`) |
| 2b | `§1`, `§4`, `§5` | Expose `"min"`/`"max"` on `gx-server` wire `decision` + re-bless `wire.txt` golden | Built (`#5372`) |
| 2c | `§1`, `§5` | Compile-time refusal of `Opcode::ChooseMay` inside non-`EVENT_GROUP` `FOR_EACH_OBJ` (`gx-compile/src/routine/validate.rs`) | Built (`#5375`) |
| 3a | `§1`, `§5` | Always open CR 508.1a / 509.1a combat undo marks + `CALLER_OVER_MARK` deferred closing (`gx-state`/`gx-core`) | Built (`#5367`) |
| 3b | `§1`, `§4`, `§5` | Exact `BlockProblem` `skip_mask: u64` + `MaxBlockers` `a_cap` + zero-alloc `combat::{can_skip, options_excluding, set_slot, has_slot}` | Built (`#5389`) |
| 4 | `§2`, `§3`, `§10`, `§11` | `PlayMode` (`#5364`); `SeatView` completeness (`00cbe30f3`, `#5371`) + `gx_encode::templates` (`#5370`); `ViewerHandles` + `ObservationMemory`/`BeliefPins`/`Redeal::world_of_pinned` (`#5359`) | Built (`#5359`, `#5364`, `#5370`, `#5371`) |
| 5a | `§4`, `§5` | Clean-room `gx-server::spellbench` (`n2` `Session<P>`, 21-row codec), exact `spellbench::combat`, `spellbench::proto` NDJSON + `gx-spellbench` CLI | Built (`#5386`, `#5397`, `#5400`) |
| 5b | `§7` | `gx_infer::batch` binary framing + async coalescing `UdsBatchClient`/`LocalBatchAdapter`; `gx_search::batched` coroutine leaf-batched IS-MCTS | Built (`#5377`, `#5379`) |
| 5c | `§8` | `gx_log::train::search` (`gxsearch/1` search-stats recording format) | Built (`#5361`) |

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
