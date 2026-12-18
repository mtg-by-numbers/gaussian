# CR 112 Spells

A spell is an object in the stack zone whose card definition (or copied
copiable values) comes from the program. The `Cast` frame moves it there
(CR 601.2a), `chars` gives it characteristics like any other object, and the
`Resolve` frame runs its spell abilities. Mechanisms:
[IR, program and filters](../hld/02-ir-program-filters.md),
[casting and resolving](../hld/05-cast-resolve.md),
[copies and faces](../hld/11-copy-faces.md). Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 112 | Group title | none | `definition` | none |
| 112.1 | A spell is a card on the stack, from the first step of casting until it resolves, is countered or leaves | `gx-core::control::cast` (moves the card, 601.2a), `gx-state::zone` | `frame` | follows: spell on stack; gx follows (1 scn): `scenarios/112/a-spell-is-a-card-on-the-stack.scn` |
| 112.1a | A copy of a spell is a spell with no card | `gx-state::store` object with no `card` program id, copiable values from `gx-view::chars` | `table` | follows; gx follows |
| 112.1b | Casting a copy of a card makes that copy a spell | `gx-core::control::cast` `commit`: the prepare spell's copy, cast from exile, is a spell that cast abilities see (CR 707.12) | `frame` | follows; gx follows: scenario a-cast-copy-of-a-card-is-a-spell (a prepared card's copy, cast beside a cast watcher); the prepare spell is the only copy cast that compiles |
| 112.2 | Spell owner and controller; a copy's owner is the player who put it on the stack | `gx-state::store` owner and `CONTROLLER`, set by the `Cast` frame or by `gx-state::event::emit::copies` `fold_copy_stack` for a copy (owner and controller the seat that put it on the stack); scenario `a-copy-of-a-spell-is-controlled-by-the-player-who-put-it-on-the-stack` (four seats), mutant `CopyKeepsOriginalController` (`rules_r6`); a copy's owner is set but no scenario observes it | `event` | follows: copy owner per OPS.md; gx partial: a cast spell's owner and controller come from real cards, and a real card that copies a target spell or itself lowers to a spell copy (`COPY_STACK_OBJECT`, scenarios under `scenarios/707/`), so the copy's controller has a real producer |
| 112.2a | A created copy a player may cast is owned by that player | none built: no effect creates a copy of a card for a player to cast (`gx-core::exec::sets` marks the copy cast unbuilt, CR 707.12) | `op` | follows; gx unbuilt: no effect creates a castable copy of a card |
| 112.3 | A noncopy spell's characteristics are its card's, modified by continuous effects | `gx-view::chars` from the face table; scenario `a-noncopy-spell-reads-its-printed-characteristics-as-modified`, mutant `EffectsNotApplied` (`rules_scn_107_112`) | `view` | follows; gx follows |
| 112.4 | Effects that change a permanent spell keep applying to the permanent | `gx-state::event::emit` `ZoneMove` fold re-keys the effect records scoped to the spell to the permanent's `ObjRef` across the stack-to-battlefield move (CR 400.7 exception); scenario `an-effect-on-a-creature-spell-carries-to-the-permanent` | `event` | follows; gx follows (2 scn): `scenarios/400/a-control-effect-on-a-creature-spell-carries-to-the-permanent.scn` |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`stack.go#Engine.resolveTop`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/stack.go) | follows 7 of 7 rows | Coverage rows 112.1 to 112.4: spell on the stack; copy owner per gorge's ops notes. |
| Forge | [`GameAction.java:232`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L232) | not established | Cites 112.2 once; behaviour not read for this doc. |
| XMage | none cited | not established | No citation of group 112; not read. |
| phase.rs | [`derived_views.rs:560`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/derived_views.rs#L560), [`casting_costs.rs:1133`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/casting_costs.rs#L1133) | not established | Cites 112.1 21 times and 112.2 23 times; behaviour not read for this doc. |

## Scenarios

| Scenario | Proves |
|---|---|
| Copy a spell an opponent cast: the copy's owner and controller are the copier | 112.1a, 112.2 |
| An effect makes a creature spell blue while on the stack; the permanent stays blue | 112.4 |
| A creature spell shows its printed power on the stack and the larger power while a pump applies | 112.3 |
| Cast a copy of a card from exile: it is a spell and can be countered | 112.1b, 112.2a |
