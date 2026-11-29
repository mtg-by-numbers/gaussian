# Open questions

Twenty-one questions are open: five need the operator, four need a rules ruling,
eight are settled by measurement at G0, and four are design calls for the lead.
Everything else the agents and reviews raised is decided in
[lead decisions](hld/00-decisions.md). Each row names the doc that changes
when it is answered.

```mermaid
flowchart LR
  OP["operator: 5"] --> SC["scope and dates"]
  RU["rulings: 4"] --> SN["a scenario<br/>settles each"]
  ME["measurements: 8"] --> G0["G0 bench on<br/>Commander corpus"]
  LD["lead: 4"] --> NW["next fix wave"]
```

## For the operator

| # | Question | Recommendation | Changes | Needed by |
|---|---|---|---|---|

| O2 | Do the Un-set mechanics stay out: Assemble, Attractions, space sculptor, visit (CR 701.45, 701.51, 701.52, 717)? | Yes, out. They are not legal in Commander or any constructed format we target. | [701](rules/701-choices-and-faces.md), [714-722](rules/714-722-card-frames.md), [702-b](rules/702-b-state.md) | G1 |
| O3 | Does hidden agenda stay out with Conspiracy Draft (CR 702, 905)? | Yes, out, with the rest of Conspiracy Draft. | [702-b](rules/702-b-statics.md), [904-905](rules/904-905-archenemy-conspiracy.md) | G1 |
| O4 | What happens to gorge and dirac? (scope doc row 4) | gorge goes to maintenance at G0 and becomes an oracle; dirac freezes (refusals only). | scope doc | G0 |
| O5 | Gate dates (scope doc row 15) | Date G0 from the end of this spike; keep four weeks between gates. | scope doc | end of spike |
| O6 | When does Phase 0 end and the repo go to GitHub? | When the rules sweep is done, `check.py` and the render check are clean, and you have read the core topics. | README | now |

## Decided

| # | Question | Decision |
|---|---|---|
| O1 | Is Two-Headed Giant (CR 810, two teams of two sharing a life total and turns) in scope? | Out of scope this year (operator unfamiliar with it, 11-28; lead took the recommendation). Adding it later costs one team field in the seat record and the shared-turn rules of CR 805. |

## Rulings needed

Each is settled by finding the ruling (or the CR text that decides it) and
writing the scenario that tells the two readings apart.

| # | Question | Current design | Doc |
|---|---|---|---|
| R1 | CR 613.8b: inside a dependency loop, does an effect still wait for an effect outside the loop? | waits (as phase.rs); Forge can apply it first | [06](hld/06-layers.md) |
| R2 | CR 616.1: when one event affects objects with different controllers, is splitting it into one sub-event per decider in APNAP order always equivalent? CR 614.12b hints at a batch-level choice. | split per decider | [07](hld/07-replacement.md) |
| R3 | CR 733: which mana abilities cannot be reversed when a cast fails (those that reveal cards or draw)? 04 and 05 must agree. | 04 moves the mark past them; 05 to align | [04](hld/04-control-stack.md), [05](hld/05-cast-resolve.md) |
| R4 | Removal from combat on type loss happens at the next event boundary, not mid-routine. Is that observable on any card? | event boundary | [10](hld/10-combat.md) |

## Measured at G0

Settled by the G0 bench on the Commander corpus. A capacity that real play
exceeds is a capacity stall, counted and gated, never silent.

| # | What | Proposed | Doc |
|---|---|---|---|
| M1 | Index entry caps at four seats | 128 replacement, 256 trigger | [07](hld/07-replacement.md), [08](hld/08-triggers.md) |
| M2 | Coupled mana sources per seat (filter lands, one colour for several mana, side costs) | 6 | [05](hld/05-cast-resolve.md) |
| M3 | Combatants and block pairs at eight seats | 255 and 256 | [10](hld/10-combat.md) |
| M4 | `chars` spill pool, undo mark buffer, control-stack depth | spill per ledger; 16 KB; 48 frames | [01](hld/01-store-identity-zones.md), [03](hld/03-events-journal.md), [04](hld/04-control-stack.md) |
| M5 | Four-seat store against 64 KB after the ledger rebuild | being rebuilt now | [01](hld/01-store-identity-zones.md) |
| M6 | Is replaying Forge and XMage from game start with scripted chance results fast enough deep in eight-seat games, or do they need blob importers? | replay first | [12](hld/12-state-blob.md) |
| M7 | Copy `derived` on fork, or rebuild `cast_cand` lazily? | copy | [05](hld/05-cast-resolve.md), [14](hld/14-speed-alloc.md) |
| M8 | dirac's rules-only instructions per transition, as the yardstick | re-measure without bot search | [14](hld/14-speed-alloc.md) |

## For the lead (next fix wave)

| # | Question | Leaning | Doc |
|---|---|---|---|
| L1 | Which 48 keywords get signature bits? | a census of every filter and check in the IR decides | [02](hld/02-ir-program-filters.md) |
| L2 | Fork oracle-grammar for the constructs it refuses? | yes, a fork whose patches go upstream | [02](hld/02-ir-program-filters.md) |
| L3 | Card pool for determinising an opponent whose list has not been seen | the format's legal pool weighted by the commander's colour identity | [12](hld/12-state-blob.md) |
| L4 | Second outside review: rules and cross-engine gaps (snow and per-pip mana restrictions, coupled non-mana costs, target-dependent cost changes, CR 613.6 "started" per effect, statics created mid-walk, dependency clusters, banding's blocked status (702.22h, i), taxed requirement edges and edge weights, canonical timestamp ties, the removed damage-assignment order) | queued as fixes, not questions | 05, 06, 10, 12 |
