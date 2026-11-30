# CR 114 Emblems

An emblem is a slot in the command zone with the `emblem` status bit, a
controller and an ability list from a program-side emblem definition; it has no
other characteristics. Its abilities enter `trig_index`, `repl_index` and `ce`
like any other object's, because those indexes include command-zone slots whose
`emblem` bit is set. Mechanisms: [store, identity and zones](../hld/01-store-identity-zones.md),
[triggers](../hld/08-triggers.md), [layers](../hld/06-layers.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 114 | Group title | none | `definition` | none |
| 114.1 | Effects put emblems into the command zone | `gx-state::zone` `ZoneMove{cause Create}` into the command zone | `event` | follows |
| 114.2 | "[Player] gets an emblem with [ability]" | `gx-compile::routine` emblem definition and `CREATE_EMBLEM` op | `compile` | follows |
| 114.3 | No characteristics but its abilities | `gx-view::chars` emblem entry (abilities only, empty signature bits) | `view` | follows |
| 114.4 | Emblem abilities function in the command zone | `gx-view::trig_index` and `ce` include command-zone slots with the `emblem` bit | `index` | follows |
| 114.5 | Neither a card nor a permanent | `gx-compile::filter` object kinds exclude emblems from card and permanent predicates | `compile` | follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | follows 5 of 5 | Emblems are Effect objects; their phase triggers recur for the Effect's lifetime. |
| Forge | [`Card.isEmblem`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L5770) | not established | An emblem is a `Card` with an emblem flag; whether every card or permanent predicate excludes it (114.5) was not traced. |
| XMage | [`Emblem`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/command/Emblem.java#L6) | not established | A command object type of its own, separate from cards, so 114.5 holds by type; functioning not traced. |
| phase.rs | [`object_functions`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/functioning_abilities.rs#L141) | 114.4 correct | A command-zone object functions only if it is an emblem, unless one of its definitions opts in for the command zone (CR 113.6b). |

## Scenarios

| Scenario | Proves |
|---|---|
| A planeswalker's ultimate gives an emblem; the emblem's trigger fires the next upkeep after the planeswalker is gone | 114.1, 114.4 |
| "Destroy target permanent" can't target an emblem; "exile target card" can't either | 114.5 |
| An emblem has no colour, so "protection from white" doesn't stop its damage | 114.3 |
