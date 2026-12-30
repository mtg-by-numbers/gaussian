# CR 604 Handling Static Abilities

A static ability is a `ce` entry, never an op: compile turns it into effect
parts (one per layer or sublayer) with a filter and a zone mask, and the `ce` view
lists it whenever its source is in a zone the mask names. Characteristic-
defining abilities are entries flagged `cda` that function in every zone and
apply first in their layer. Mechanism: [continuous effects and layers](../hld/06-layers.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 604 | Group title | none | `definition` | none |
| 604.1 | Statics are statements that are always true; they are not activated or triggered | `gx-compile::routine` static lowering to effect parts | `compile` | follows: statics always on in their zone; gx follows |
| 604.2 | Statics create continuous effects, some of them prevention or replacement, active while the source is in its zone | `gx-view::ce` entries; replacement parts to `gx-view::repl_index` | `view` | follows: controller scope and `other` source exclusion (`scenarios/604/an-anthem-pumps-only-its-controllers-creatures.scn`, `scenarios/604/another-creature-you-control-excludes-the-source.scn`); gx follows |
| 604.3 | Characteristic-defining abilities | `gx-view::ce` `cda` flag, zone mask = all zones (a counted size applies in exile: `scenarios/604/a-cda-sets-size-to-a-count.scn`, `CdaBattlefieldOnly`; a count of cards in graveyards (`COUNT_YARD`) compiles as a size and counts the creature itself once it is in a graveyard: `scenarios/604/a-cda-counts-cards-in-graveyards.scn`) | `view` | follows; gx follows |
| 604.3a | The criteria that make a static a CDA | `gx-compile::cda` counted-size CDA to a layer 7a set part | `compile` | partial: counted-size CDAs of the card itself lower as a layer 7a set (`scenarios/604/a-counted-size-cda-is-set-in-the-first-size-layer.scn`); the colours a card sets for itself are its face's (`scenarios/604/real-cards-set-their-own-colours-in-every-zone.scn`), and a card under the top of a merged permanent gives it those (`gx_prog::cda::COLOURS_BY_ABILITY`, engine point `merged-lower-colours-unread`); type, subtype and fixed-size CDAs are refused by name (`engine:cda types`, `engine:cda size`) |
| 604.4 | Attached permanents' statics modify the object they are attached to without targeting | `gx-compile::filter` "attached-to" filter on `ATTACH` | `filter` | follows: attachment statics don't target; gx follows |
| 604.5 | Statics that function while the spell is on the stack | `gx-compile::routine` zone mask names the stack (`scenarios/604/a-cost-reducer-in-hand-reduces-only-its-own-spell.scn`, `SelfStaticOnlyOnBattlefield`) | `compile` | follows; gx follows |
| 604.6 | Statics that function in a zone the card could be cast or played from | `gx-compile::routine` zone mask names that zone (`scenarios/604/a-graveyard-permission-works-only-from-the-graveyard.scn`, `YardPermissionIgnored`) | `compile` | follows; gx follows |
| 604.7 | Statics never use last known information | `gx-view::ce` entry dies with its source; no LKI read path for statics | `view` | unknown: not traced; gx follows: scenario `a-static-effect-ends-when-its-source-leaves` |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`cda.go`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/cda.go) | follows 6 of 9, partial 1, unknown 1 | Zone admission helpers gate each static by its zone; CDA P/T is read in every zone (tests for CDA power in the library). 604.3a and 604.7 not traced. |
| Forge | [`checkStaticAbilities`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1076) | 604.2, 604.3 correct; others not established | Every card in the game is scanned and each continuous static joins only if its zone check passes; CDAs sort first. |
| XMage | [`ContinuousEffects.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L973) | 604.3 partial | CDA P/T is a separate 7a pass gated on the ability still being on its source; layers 2 to 6 have no CDA-first ordering in `applyLayer`. |
| phase.rs | [`order_with_dependencies`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L10058) | 604.3 correct; others not established | CDA entries sort before all others in every layer; a CDA is never dependent on a non-CDA. |

## Scenarios

| Scenario | Proves |
|---|---|
| A creature with a CDA P/T counts its graveyard in hand, on the stack and on the battlefield | 604.3, 604.3a |
| A spell's "can't be countered" static works on the stack | 604.5 |
| An Aura's P/T bonus applies to a hexproof creature it enchants | 604.4 |
| A lord leaves the battlefield in response to a spell: its bonus is gone when the spell resolves | 604.7 |
| A creature with "other creatures you control get +1/+1" excludes itself while pumping allies entering before or after it (`scenarios/604/another-creature-you-control-excludes-the-source.scn`) | 604.2 |
