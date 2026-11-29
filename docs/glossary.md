# Glossary

One word per concept. Every doc uses these terms and no synonyms. A doc that
needs a new term adds it under its own *Glossary additions*; it is merged here.
CR terms keep their CR meaning; where gaussian needs a narrower word, the table
says which.

```mermaid
flowchart LR
  subgraph build[Build time]
    OT[Oracle text] --> FE[front end<br/>oracle-grammar] --> IR[IR] --> CO[compile] --> PR[(program)]
  end
  subgraph run[Run time, per game]
    PR --> EX[exec]
    ST[(store)] --> EX
    EX -->|emit| EV[event] -->|write-set| ST
    ST -->|dirty facets| DV[derive] --> VW[(views)]
    VW --> EX
    CS[control stack<br/>in the store] --> EX
    EX -->|decision| SEAT[seat]
    SEAT -->|action| EX
  end
  ST --> BL[state blob]
  ST --> SV[seat view] --> ENC[encoder]
```

## Build time

| Term | Meaning | Not |
|---|---|---|
| **Oracle text** | A card's current official rules wording. Input to the front end only; never stored in the program. | printed text |
| **front end** | The one translator from Oracle text to IR: oracle-grammar or our fork of it. | a second front end (there is none) |
| **IR** | The source-neutral, typed, closed description of what a card's rules text means. Published in the repo. | the program |
| **compile** | Lowering IR to the program: filters to signature masks, effects to routines, keywords expanded to abilities. | parse |
| **program** | The immutable, shared result of compile for one game: card definitions, routines, filters, tables. Never mutated during play; every fork shares it. | the store |
| **card definition** | A card's entry in the program: faces, characteristics, abilities (as routine ids), and its keyword set. | an object |
| **routine** | A sequence of ops for one effect, cost, condition or replacement. Run by exec. | a function in Rust |
| **op** | One 8-byte instruction of a routine. | an event |
| **filter** | A compiled predicate over an object or player: a signature-mask test, then residual ops when needed. Carries a read-set. | a target |
| **signature** | A 128-bit word per object that summarises its characteristics and status for filters (types, colours, supertypes, keyword bits, tapped, token, and so on). Part of the `chars` view. | a hash |

## Run time

| Term | Meaning | Not |
|---|---|---|
| **store** | The flat, pointer-free, `Copy` buffer that holds all mutable game state, 64 KB or less at four seats. Fork is a `memcpy`. | the program; the stack zone |
| **facet** | A named, separately versioned part of the state: `ZONE`, `CONTROLLER`, `COUNTERS`, `DAMAGE`, `TAPPED`, `LIFE`, `CHARS_TYPES`, and so on. Facet sets are 64-bit masks. | a field |
| **slot** | A fixed index in the store's object table. Reused after an object leaves. | an object |
| **object** | CR 109: a card, token, copy, spell, ability on the stack or emblem. In the store, an object is a slot at one incarnation. | a card definition |
| **incarnation** | A 16-bit counter on a slot, bumped whenever its object becomes a new object (CR 400.7). | a timestamp |
| **ObjRef** | `(slot u16, incarnation u16)`: the only way to name an object. A stale ObjRef fails to resolve, which is how CR 400.7 is enforced. | a pointer |
| **player** | CR 102. Stored at a **seat**. | seat |
| **seat** | A player's index (0 to 3) in the store, and the decision-maker attached to it (a human, a bot, a test). | player |
| **control stack** | The engine's position in the rules procedure: a stack of frames kept inside the store. | the **stack zone** (CR 405), always written in full |
| **frame** | One resumable procedure on the control stack: `Turn`, `Step`, `Priority`, `Cast`, `Activate`, `Resolve`, `Choose`, `TriggerOrder`, `Sba`, `CombatDamage`, and so on. Holds its own registers. | a call stack frame |
| **exec** | The interpreter that runs routines and frames against the store. | the server |
| **step()** | Runs exec until a decision is needed or the game ends. | a turn step (CR 500), always written in full |
| **decision** | A point where a seat must choose. Lists the legal actions. | a choice (CR term for what a player chooses) |
| **action** | A seat's answer to a decision: an index into its legal actions. | an event; a keyword action (CR 701) |
| **transition** | `apply(action)` followed by `step()` up to the next decision. The unit every speed budget is counted in. | a turn |
| **event** | The only kind of mutation. `emit(event)` is the single door into the store. Each event kind has a static write-set. | a trigger event (CR 603.2), which is an event matched by a trigger |
| **write-set** | The facets an event kind can change. Static, declared with the kind. | |
| **read-set** | The facets a filter, routine or view reads. `self_reads` for the object tested, `ctx_reads` for the source or controller. | |
| **dirty** | Facets written since a view last refreshed: per-object dirty bits plus a generation per facet. | |
| **generation** | A facet's version counter, bumped by every write. | a timestamp |
| **view** | Data derived from the store and cached: `chars`, `ce`, `trig_index`, `repl_index`, `sba_cand`, `mana_potential`, `cast_cand`, `seat_view`. Refreshed only where its read-set meets dirty facets. | a seat view; a UI view |
| **derive** | Refreshing views from dirty facets, in dependency order. | compile |
| **chars** | The view holding each object's characteristics after CR 613 (copiable values, control, text, types, colours, abilities, P/T) and its signature. | printed characteristics |
| **continuous effect set** (`ce`) | The view listing active continuous effects with their layer, timestamp, dependencies and affected set. | |
| **LKI** | Last known information: the `chars` of an object as it last existed, kept when it leaves a zone (CR 608.2h, 603.10). | a snapshot of the store |
| **journal** | The record of emitted events: `NoJournal`, `Undo` (enough to roll back) or `Full` (enough to replay and export). A type parameter. | the log |
| **fork** | A copy of the store for search: a `memcpy` of its bytes. | a thread |
| **verify** | A build feature that recomputes every view from scratch after each transition and fails on any difference from the incremental result. | a test |
| **seat view** | What one seat may know: the store with hidden information removed or abstracted. | a view |
| **encoder** | Turns a seat view into fixed-layout rows of numbers. | a serializer |
| **state blob** | The canonical, engine-neutral, full-information byte form of a game at a decision. Every engine we compare against exports it; a blob plus actions is a replay. | the store's own bytes |
| **replay** | A state blob plus the actions after it. | a log |

## Correctness

| Term | Meaning |
|---|---|
| **home** | Where gaussian implements a rule: a module from the [module map](hld/00-overview.md#module-map) plus a mechanism. |
| **mechanism** | One of: `frame`, `op`, `event`, `view`, `filter`, `check`, `index`, `table`, `compile`, `front`, `decision`, `definition`, `out-of-scope`. |
| **check** | A predicate exec evaluates at a fixed point: a state-based action (CR 704), a legality test, a restriction. |
| **index** | An entry in `trig_index` or `repl_index` that matches events cheaply. |
| **scenario** | A test: a starting state, actions, expected results, and the CR ids it proves. |
| **ledger** | The generated table of every CR id with a status computed from scenarios. |
| **follows / partial / deviates / absent** | A rule's status in an engine, from evidence. *not established* when there is none. |
| **reference engine** | gorge, Forge, XMage or phase.rs, at the pins in `tools/spike/pins.toml`. |

## The same idea in each engine

Concepts gaussian keeps and where the reference engines hold them. The columns
are pinned source; `tools/spike/refs.py` gives line-level links per rule.

| gaussian | gorge | Forge | XMage | phase.rs |
|---|---|---|---|---|
| store | [`state.Game`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/game.go) | `Game` + `GameState` objects | [`GameState`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameState.java) | `GameState` ([types/game_state.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs)) |
| event, `emit` | [`events.Apply`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/events/apply.go#L155) | none: direct mutation | none: direct mutation, `GameEvent` for triggers | none: direct mutation |
| control stack, frame | Go call stack plus pending asks | Java call stack, [`PhaseHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/phase/PhaseHandler.java) | Java call stack, [`Turn`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/turn/Turn.java) | `WaitingFor` ([types/game_state.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L17201)) |
| `chars` view (CR 613) | [`chars.Compute`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/chars/derive.go) | [`GameAction.checkStaticAbilities`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1076) | [`ContinuousEffects.apply`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ContinuousEffects.java#L973) | [game/layers.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs) |
| `repl_index` | engine/rules replacement | [`ReplacementHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/replacement/ReplacementHandler.java) | [`ReplacementEffect`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/ReplacementEffect.java) in `ContinuousEffects` | [game/replacement.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/replacement.rs) |
| `trig_index` | engine/rules/trigmatch | [`TriggerHandler`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java) | [`TriggeredAbilities`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java) | [game/trigger_index.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs) |
| `Sba` frame, checks | engine/rules SBA | [`GameAction.checkStateEffects`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1400) | [`GameImpl.checkStateBasedActions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2389) | [game/sba.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs) |
| stack zone | engine/state stack | [`MagicStack`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java) | [`SpellStack`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/stack/SpellStack.java) | [game/stack.rs](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/stack.rs) |
| routine, op | `effects` package, IR handlers | `AbilityEffect` per [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java) | `OneShotEffect` subclasses | game/effects/ |
| watcher-style history | event log reads | card-level remembered state | [`Watcher`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/watchers/Watcher.java) | per-feature state |
| fork | `state.Game` clone | `GameSnapshot` | `GameState.copy()` | `GameState` `Clone` |

## Glossary additions

Docs append proposed terms here in their own file; the spike lead merges them.
