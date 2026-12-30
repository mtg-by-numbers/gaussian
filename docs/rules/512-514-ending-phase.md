# CR 512 to 514 Ending Phase, End Step and Cleanup Step

The end step is an ordinary `Step` frame with priority. The cleanup step is a
`Step` frame with no priority stage: discard to hand size, then one event batch that
clears damage and ends "until end of turn" and "this turn" effects, then a
check that gives priority and repeats cleanup only when state-based actions or
triggers appeared (CR 514.3a). Mechanism:
[turn, priority and the control stack](../hld/04-control-stack.md);
continuous-effect expiry: [layers](../hld/06-layers.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 512 from Discard to Priority: 5 boxes, coloured steps, decisions and stores.](img/512-514-ending-phase-1.svg)

The active player discards to maximum hand size (514.1). Then, at once, marked
damage is removed and effects lasting until end of turn end (514.2). If a
state-based action happens or a trigger is pending, players get priority, and
when all pass with an empty stack another cleanup step follows (514.3a).

| Facet | Read | Written |
|---|---|---|
| hand size limit in the seat record, `ZONE` of hand | yes | `ZoneMove` cause Discard |
| `DAMAGE`, `DEATHTOUCHED` | yes | `ClearDamage` (one event batch, phased-out permanents included) |
| `CE` durations "until end of turn", "this turn" | yes | `CeEnd` |
| `sba_cand`, `PENDING` | yes, 514.3a test | no |

Cost: one discard decision when over the limit, one `ClearDamage` per damaged
permanent, a `ce` expiry probe by duration. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 512 | Group title | none | `definition` | none |
| 512.1 | Ending phase: end and cleanup | `gx-prog::table` base turn plan | `table` | follows; gx follows |
| 513 | Group title | none | `definition` | none |
| 513.1 | End step: no turn-based actions; active player gets priority | `gx-core::control::step` | `frame` | follows; gx follows |
| 513.1a | Older "at end of turn" wording means the end step | `gx-front::ogram` maps the old trigger wording to the end-step trigger | `front` | n/a: errata note only |
| 513.2 | An end-step trigger on a permanent entering during the end step waits for the next turn | `gx-core::trigger` probe only on `StepBegin` | `index` | follows; gx follows |
| 514 | Group title | none | `definition` | none |
| 514.1 | Discard down to maximum hand size | `gx-core::control::step` cleanup Discard stage, `Choose` for the discarding seat; cards that can't be discarded are not listed and stay (614.17b, `control::choose::discard`) | `frame` | follows; gx follows |
| 514.2 | Damage removed and end-of-turn effects end, simultaneously | `gx-core::control::step` cleanup: one event batch of `ClearDamage` and `CeEnd` | `frame` | follows; gx follows |
| 514.3 | Normally no priority in cleanup | `gx-core::control::step` cleanup has no Priority stage by default | `frame` | follows; gx follows |
| 514.3a | SBAs or triggers in cleanup: priority, then another cleanup | `gx-core::control::step` cleanup Check stage, repeat count register; a delayed trigger "at the beginning of the next cleanup step" has the step's own id (`gx-ir::ability::Step::Cleanup`), and one made in a cleanup step waits for the next (scenario `three-real-tokens-are-exiled-in-the-cleanup-step-and-ones-made-in-it-in-the-next`) | `frame` | follows; gx follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`step`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/turn.go#L740) | follows 8 of 9 rows, 1 n/a | Coverage rows: until-end-of-turn text changes end at 514.2 too; step triggers fire only on the step change (513.2). |
| Forge | [`onPhaseBegin`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L240) | 514.3a correct; others not established | In the cleanup branch, a true result from `checkStateEffects` sets `bRepeatCleanup` and gives priority ([425](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L425)), and the next phase change re-enters cleanup instead of the next turn ([156](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java#L156)). |
| XMage | 4 cites in 514 | not established | No behaviour read for this doc. |
| phase.rs | 8 cites | not established | No behaviour read for this doc. |

## Scenarios

| Scenario | Proves |
|---|---|
| Nine cards in hand at cleanup: discard two, chosen by the active player | 514.1 |
| A creature with 3 damage and a +3/+3 until end of turn: both end at once; it survives | 514.2 |
| A discard in cleanup triggers a madness-style ability: priority, then another cleanup | 514.3a |
| A permanent with "at the beginning of the end step" enters during the end step: no trigger this turn | 513.2 |
