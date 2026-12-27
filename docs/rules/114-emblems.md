# CR 114 Emblems

An emblem is a slot in the command zone with no commander mark and a face with
no card types (`gx-view::emblem::is_emblem`; no store bit), a controller and an
ability list from a program-side emblem definition; it has no other
characteristics. Its triggered and static abilities enter `trig_index` and `ce`
like any other object's, because those indexes include such command-zone
slots. Its activated abilities are
listed from there for its owner (`gx-core::control::activate::hand`); its mana abilities and its
replacement abilities are not yet. Mechanisms: [store, identity and zones](../hld/01-store-identity-zones.md),
[triggers](../hld/08-triggers.md), [layers](../hld/06-layers.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 114 | Group title | none | `definition` | none |
| 114.1 | Effects put emblems into the command zone | `gx-state::zone` `ZoneMove{cause Create}` into the command zone | `event` | follows; gx follows |
| 114.2 | "[Player] gets an emblem with [ability]" | `gx-compile::routine` emblem definition and `CREATE_EMBLEM` op | `compile` | follows; gx follows (1 scn): `scenarios/114/an-effect-gives-its-controller-an-emblem.scn` |
| 114.3 | No characteristics but its abilities | `gx-view::chars` emblem entry: no types, colours, mana value or name | `view` | follows; gx follows |
| 114.4 | Emblem abilities function in the command zone | `gx-view::emblem::functions` and `static_zones`, read by `trig_index` and `ce`; an emblem made after a creature type was chosen keeps its own copy of the type (CR 607.2d, `gx-core::chosen::handed_on`; `a-real-emblem-keeps-the-creature-type-chosen-as-it-was-made`, engine point `emblem-forgets-chosen-type`); its owner activates its activated ability there (`gx-core::control::activate::hand::works_in_command`; `a-real-emblem-s-activated-ability-is-its-owner-s-from-the-command-zone`, engine point `emblem-ability-for-opponents`); an ability the emblem gives to lands is the lands', not the emblem's (`a-real-emblem-gives-islands-an-ability-that-draws-a-card`, `a-real-emblem-gives-mountains-an-ability-that-deals-damage`, wrong compile `emblem-given-ability-in-command`) | `index` | follows; gx follows |
| 114.5 | Neither a card nor a permanent | `gx-view::emblem::status_bits`: the signature's card and permanent bits are clear | `compile` | follows; gx follows |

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
| A spell gives its controller an emblem in the command zone | 114.1, 114.2 |
| The emblem's upkeep trigger fires at its controller's next upkeep, and only there | 114.4 |
| The emblem's static +1/+1 buffs its controller's creatures, not another seat's | 114.4 |
| The emblem's signature has neither the card nor the permanent bit | 114.5 |
| The emblem has no card type, colour, mana value or name | 114.3 |
