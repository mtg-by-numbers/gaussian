# Open questions

Fifteen questions are open: four need a rules ruling,
eight are settled by measurement at G0, and three are design calls for the lead.
Everything else the agents and reviews raised is decided in
[lead decisions](hld/00-decisions.md). Each row names the doc that changes
when it is answered.

```mermaid
flowchart LR
  RU["rulings: 4"] --> SN["a scenario<br/>settles each"]
  ME["measurements: 8"] --> G0["G0 bench on<br/>Commander corpus"]
  LD["lead: 3"] --> NW["next fix wave"]
```

## Decided

| # | Question | Decision |
|---|---|---|
| O2 | Un-set mechanics and hidden agenda | Deferred, not dropped: everything gets in, each deferred rule with a landing plan that only adds (operator, 11-28; D23, D24). |
| O4 | What happens to gorge and dirac? | gorge goes to maintenance, fixes only; dirac keeps trickling along (operator, 11-28). |
| O5 | Gate dates | G0 on 2026-11-29; something mostly playable by 2026-12-31 (operator, 11-28). |
| O6 | When does Phase 0 end and the repo go to GitHub? | Ended 2026-11-28: every check clean and the docs pushed to `mtg-by-numbers/gaussian` as the checked-in HLD (operator, 11-28). |
| O1 | Is Two-Headed Giant (CR 810, two teams of two sharing a life total and turns) in scope? | Deferred (operator unfamiliar with it, 11-28); under D23 it lands later through the reserved team field (D24) and the shared-turn rules of CR 805. |

## Rulings needed

Each is settled by finding the ruling (or the CR text that decides it) and
writing the scenario that tells the two readings apart.

| # | Question | Current design | Doc |
|---|---|---|---|
| R1 | CR 613.8b: inside a dependency loop, does an effect still wait for an effect outside the loop? | waits (as phase.rs); Forge can apply it first | [06](hld/06-layers.md) |
| R2 | CR 616.1: when one event affects objects with different controllers, is splitting it into one sub-event per decider in APNAP order always equivalent? CR 614.12b hints at a batch-level choice. | split per decider | [07](hld/07-replacement.md) |
| R3 | CR 734: which mana abilities cannot be reversed when a cast fails (those that reveal cards or draw)? 04 and 05 must agree. | 04 moves the mark past them; 05 to align | [04](hld/04-control-stack.md), [05](hld/05-cast-resolve.md) |
| R4 | Removal from combat on type loss happens at the next event boundary, not mid-routine. Is that observable on any card? | event boundary | [10](hld/10-combat.md) |

## Measured at G0

Settled by the G0 bench on the Commander corpus. A capacity that real play
exceeds is a capacity stall, counted and gated, never silent.

<details>
<summary>Full numbers: measured at G0, 8 rows</summary>

| # | What | Proposed | Doc |
|---|---|---|---|
| M1 | Index entry caps at four seats | E = S/4 replacement, S/2 trigger ([01](hld/01-store-identity-zones.md#byte-ledger)) | [07](hld/07-replacement.md), [08](hld/08-triggers.md) |
| M2 | Coupled mana sources per seat (filter lands, one colour for several mana, side costs) | **decided 2026-11-29 (owner):** every mana ability of a source counts; a source with several one-unit abilities is one unit with a type mask; payment is one exact matching; 40 flexible units per seat, past that the first ability and a `mana_approx` count; sources with a mana or side cost are still not counted (6 coupled, not built) | [05](hld/05-cast-resolve.md#mana-potential-built) |
| M3 | Combatant and block-pair rows | S/4 each ([01](hld/01-store-identity-zones.md#byte-ledger)) | [10](hld/10-combat.md) |
| M4 | `chars` spill pool, undo mark buffer, control-stack depth | spill and mark buffer per the ledger; 48 frames | [01](hld/01-store-identity-zones.md), [03](hld/03-events-journal.md), [04](hld/04-control-stack.md) |
| M5 | Four-seat store against the 128 KB ceiling ([D17](hld/00-decisions.md)) | the total and margin are in 01's ledger; G0 measures real occupancy | [01](hld/01-store-identity-zones.md) |
| M6 | Is replaying Forge and XMage from game start with scripted chance results fast enough deep in eight-seat games, or do they need blob importers? | replay first | [12](hld/12-state-blob.md) |
| M7 | Copy `derived` on fork, or rebuild `cast_cand` lazily? | copy | [05](hld/05-cast-resolve.md), [14](hld/14-speed-alloc.md) |
| M8 | dirac's rules-only instructions per transition, as the yardstick | **measured 2026-11-29:** 17,823 per posed decision in a pass-only four-seat game (about 587k per turn); numbers and workloads on the [comparison page](bench/methods.md#reference-engines) | [14](hld/14-speed-alloc.md) |

</details>

## For the lead (next fix wave)

| # | Question | Leaning | Doc |
|---|---|---|---|
| L1 | Which 48 keywords get signature bits? | **decided 2026-11-29:** the 33 keywords rules checks read at speed, then the 15 most used, from the census of the Commander pool's IR (cards using each keyword, cards asking about it); table and chart in 02 "Keyword bits"; a keyword without a bit is read from the ability list | [02](hld/02-ir-program-filters.md) |
| L2 | Fork oracle-grammar for the constructs it refuses? | **decided 2026-11-29:** fork now, so refused constructs never wait on upstream; patches are offered upstream; the choice is re-evaluated once the first card pool compiles | [02](hld/02-ir-program-filters.md) |
| L3 | Card pool for determinising an opponent whose list has not been seen | the format's legal pool weighted by the commander's colour identity | [12](hld/12-state-blob.md) |
| L4 | Second outside review: rules and cross-engine gaps (snow and per-pip mana restrictions, coupled non-mana costs, target-dependent cost changes, CR 613.6 "started" per effect, statics created mid-walk, dependency clusters, banding's blocked status (702.22h, i), taxed requirement edges and edge weights, canonical timestamp ties, the removed damage-assignment order) | queued as fixes, not questions | 05, 06, 10, 12 |
