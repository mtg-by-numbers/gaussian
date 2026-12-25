# CR 609 Effects and CR 610 One-Shot Effects

An effect is what a routine does when it runs. One-shot effects are ops that
emit events and end; continuous effects are `ce` records
([continuous effects and layers](../hld/06-layers.md)). "Do as much as
possible" (609.3) is the default of every op: an op that cannot act on an
operand skips it. Effects that change zones or phase out "until" an event
create a linked return: a delayed trigger keyed on the moved ObjRef, so the
return fails if the object became a new object. Mechanisms:
[casting, activating and resolving](../hld/05-cast-resolve.md),
[triggered abilities](../hld/08-triggers.md). Terms: [glossary](../glossary.md).

## Mechanism

![Sequence of calls for CR 609 between Resolve frame, act, store, trigger.](img/609-610-effects-1.svg)

The delayed record waits for the source's `ZoneMove` off the battlefield and holds
the exiled card's new ObjRef. If the source left before the op ran (610.3a) the
return happens at once; the card returns under its owner's control (610.3c).

| Facet | Read | Written |
|---|---|---|
| `DELAYED` delayed records | `trig_index` | `DelayedAdd`, `DelayedEnd` |
| `ZONE`, `PHASING` | the ops | `ZoneMove`, `PhaseOut`, `PhaseIn` |

Cost per transition: one delayed-trigger record (16 bytes) per "until"
effect; an "until" return that hears a zone move is a pending row that is never placed (a return at the beginning of a step is a delayed trigger, 603.7: it is placed and ordered like any trigger, 603.3b; engine point `step-return-is-one-shot`): the trigger-order step runs every return of one event into one held zone-move batch (`control::trigger::until`), with no stack object and no order decision (610.3d). The returns still wait for the trigger step, after state-based actions (follow-up SLOP-2161B). No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 609 | Group title | none | `definition` | none |
| 609.1 | An effect is what a spell or ability does | `gx-compile::routine` | `definition` | follows; gx n/a |
| 609.2 | Effects apply to permanents unless stated | `gx-compile::filter` default zone battlefield | `compile` | follows; gx follows |
| 609.3 | Do as much as possible | `gx-core::exec` ops skip impossible operands (`exec::discard` discards `min(n, hand)` without a choice when `n >= hand`; a mill past the library mills it all, `rules_scn_vz_b`) | `op` | follows; gx follows |
| 609.4 | "As though" effects | `gx-core::control::cast::flash`, `gx-core::legal` and `gx-core::mana` permission bits (scenario `an-as-though-flash-effect-applies-only-to-casting`, scoped engine point `AsThoughFlashIgnored`) | `check` | unknown: not audited; gx partial: as-though for flash and cast-from-zone only (`gx-front::lower::casting`, `control::cast::flash`) |
| 609.4a | Two "as though" conditions for the same thing | `gx-core::control::cast::flash` checks every active `FLASH_FOR` permission (scenario `two-as-though-flash-effects-each-apply`, scoped engine point `SecondAsThoughFlashIgnored`) | `check` | unknown: not audited; gx partial: multiple `flash-for` grants are each honoured on scenario cards; no combined check for other as-though kinds |
| 609.4b | Spending mana "as though it were any type" | `gx-core::mana` accept mask widened per unit or per payment | `check` | unknown: not audited; gx partial: a spell cast from the top of the library by a static permission with the any-type bit, or a spell a seat's `SPEND_ANY_TYPE` player rule covers from any zone, pays every coloured pip with any mana (`gx-core::control::cast::origin::top_permit::{any_mana, listed_any}`, `scenarios/609/spend-mana-of-any-type-on-spells-cast-from-the-top.scn`, `scenarios/609/spend-mana-as-any-type-on-spells-from-the-hand.scn`; a hybrid or Phyrexian symbol is paid as any mana, not dropped: `scenarios/609/a-hybrid-symbol-is-still-paid-with-mana-of-any-type-from-the-top.scn`); the any-type bit of a top permission pays a cast from any zone (the permanent's one static); the any-colour bit and a held permission's any-colour mark (`exile_permit`) make the five coloured pips generic and leave {C} (107.4c: `gx-core::control::cast::origin::spend`, `scenarios/609/any-colour-does-not-pay-colourless-from-the-top.scn`, `scenarios/609/any-colour-does-not-pay-colourless-from-exile.scn`); no other spend-as is read, and the front does not yet lower a bare spend-as static to the rule |
| 609.5 | Ties are resolved by the card's own text | `gx-compile::routine` tie operand | `compile` | n/a |
| 609.6 | Replacement and prevention effects are continuous effects | `gx-core::replace` | `index` | n/a |
| 609.7 | Effects that apply to damage from a source | `gx-core::replace` source filter: `source_ok` reads the entry's source code; real static preventions keyed to a source's colour, controller or card type lower in `gx-front::lower::lanes::m1p_dmgrepl` and compile in `gx-compile::routine::m1p_dmgrepl` to `repl_index::filter::{COLOUR_W..COLOUR_G, OPPONENT, CREATURE, ARTIFACT}`, the colour and artifact codes read by `gx-core::replace::source::quality` (scenarios `a-real-prevention-from-a-red-source-spares-other-colours`, `a-real-prevention-from-opponents-sources-spares-your-own`, `a-real-prevention-from-creatures-or-artifacts-reads-the-source-type`; compile toggle `PreventAmountSourceDropped`, scoped engine point `SourceQualityIgnored`) | `index` | unknown; gx partial (open: 609.7a); the title's own part follows: static preventions keyed to a source; prevention shields fixed to sources (scenarios in `615`) |
| 609.7a | Choosing a source of damage | `gx-core::control::choose` source choice filter | `decision` | unknown; gx partial: the one-source pick over permanents, spells on the stack and command-zone objects exists (`gx-core::control::choose::mixed::begin_source`, scenarios `a-source-of-damage-may-be-a-spell-on-the-stack`, `a-source-of-damage-may-be-an-object-of-the-command-zone`, `a-permanent-chosen-as-a-source-of-damage-is-the-only-one-prevented`), a shield keyed to the pick works through the recorded-object source clause and real `PreventNextFromChosenSource` lowering (`a-real-chosen-source-shield-filters-by-colour-and-consumes-once`), and resolving permanent spells carry live shield rows to their battlefield incarnation (`a-chosen-source-prevention-shield-carries-to-the-permanent`); objects that an object on the stack, a waiting shield or a delayed trigger refers to are offered too (`choose::mixed::referred`), an object that paid for a spell or ability whose text reads it among them (`cast::paid_object`, scenarios `a-real-source-pick-offers-a-creature-sacrificed-for-a-spell-that-reads-its-power`, `a-real-source-pick-offers-the-creature-sacrificed-for-a-spell-its-copy-refers-to`); an object an ability on the stack refers to is a choice too (`mixed::referred`), also its card in a graveyard (`a-real-source-pick-offers-the-card-of-a-graveyard-ability-on-the-stack`) and a token that has ceased to exist, through the slot of the ability (`gx-core::control::choose::departed`, `a-real-source-pick-offers-a-token-sacrificed-for-its-own-ability`), as is one that paid for a spell or for another object's ability, or that a target, an event, a shield or a delayed trigger names (`gx-core::act::gone_token`, `a-real-source-pick-offers-a-token-sacrificed-for-a-spell-that-reads-its-power`, `a-real-source-pick-offers-a-token-that-is-gone-and-that-a-delayed-trigger-names`), as long as something names it (`a-real-source-pick-offers-a-token-that-a-delayed-trigger-names-on-the-next-turn`, `a-real-source-pick-offers-the-third-token-of-a-turn-given-up-for-an-ability`); what may be chosen is read again when a player leaves during the choice (`a-source-pick-is-read-again-when-a-player-leaves`); open: a token is left out when no slot or fewer than two link rows are free, or when a paid object's tag cannot tell it from an older token |
| 609.7b | Resolved-effect source properties fixed at resolution | `gx-core::replace` source set captured at creation | `index` | follows; gx follows: producer `gx-front::lower::lanes::m1_t8` (`Effect::CreateShield`) (`NON_SUBTYPE_CREATURE` source clause, `gx-compile::replace::created`); scenario `a-prevention-shield-rechecks-the-source-when-damage-is-dealt` (a later static gives the attacker the excluded subtype, so its damage is not prevented and the shield is not used); the "shield prevents nothing is not used up" sentence is checked only as `events ShieldUse 0` |
| 609.7c | Static-ability source properties read continuously | `gx-core::replace` `source_ok` reads the source's properties on each event, in any zone (scenario `a-source-may-be-a-spell-on-the-stack`, scoped engine point `SourceFilterBattlefieldOnly` in `gx-core::replace`); a real "prevent all damage that would be dealt to this by creatures" static is lowered by `gx-front::lower::lanes::m1p_dmgrepl` and compiled by `gx-compile::routine::m1p_dmgrepl` to source filter `CREATURE`, read on the damage source in any zone by `gx-core::replace::source::creature` (scenario `a-real-creature-keyed-prevention-reads-sources-in-any-zone`, scoped engine point `SourceFilterBattlefieldOnly`, compile toggle `PreventionSourceClauseDropped`) | `index` | unknown; gx follows |
| 610 | Group title | none | `definition` | none |
| 610.1 | One-shot effects happen once, no duration | `gx-core::exec` ops | `op` | n/a |
| 610.2 | One-shot effects that create delayed triggers | `gx-core::exec::delay` `DELAY` (the ability's one-shot effect only records the delayed trigger; its routine runs at the event); scenario `an-ability-creates-a-delayed-trigger-for-its-controller` (nothing happens on resolution, the trigger fires at the end step), killed by `AbilityDelayNeverMade` | `index` | partial: engine proven; a real "exile target creature. Return it at the beginning of the next end step" lowers (`gx-front::lower::lanes::m1p_delayed`) to `Effect::ReturnAtNextEndStep` and compiles (`gx-compile::routine::m1p_delayed`, `until::exile`) to `LINK` and `DELAY` of the engine return at the next end step (scenarios `a-real-exile-returns-at-the-next-end-step`, `a-card-that-left-exile-is-not-returned-at-the-next-end-step`, `a-departed-controllers-next-end-step-return-does-not-happen`); a delayed trigger whose body names a target, the event's object, the source beside one, or what its own return made keeps those objects (`gx-front::lower::lanes::held_ref`, CR 603.7c); a body that names more of the creating ability refuses |
| 610.3 | Zone change "until" an event, and the return | `gx-core::trigger` delayed return keyed on linked `ObjRef` (`LINK`, `DELAY`, `ctx.event_a`); `DELAY` consumes the link; the return is a one-shot effect: its `ONE_SHOT` pending row is run by `control::trigger::until` before any trigger is placed, with the record's object in `ctx.event_a`, and dropped unplaced (no stack object) | `index` | partial: a real card's "exile ... until this leaves the battlefield" compiles to `LINK`/`DELAY` of the engine's `UNTIL_RETURN` routine (`gx-compile::routine::until`; scenario `a-real-exile-until-this-leaves-returns-the-card`); the return is done by the trigger step, after state-based actions, not right after the event (SLOP-2161B) |
| 610.3a | The event already happened (spell or activated ability): no change | `gx-core::exec` checks source live before moving | `op` | follows; gx follows |
| 610.3b | The event already happened (triggered ability): return at once | `gx-core::exec` op moves, then returns at once | `op` | follows; gx follows |
| 610.3c | Returns under its owner's control | `gx-core::exec` delayed return `ZoneMove` controller = owner | `event` | unknown: returns under owner; gx follows: scenario `exile-until-source-leaves-returns-the-card`; returns under owner's control |
| 610.3d | Several returns after simultaneous events happen together | `gx-core::control::trigger::until`: every `ONE_SHOT` row of one event batch, whichever seat controls it, runs into one batch held open (`Exec::run_held`) and is emitted once, so each object sees the others enter (603.6a); no order decision; scenario `two-until-returns-from-one-event-enter-together`, killed by engine point `until-returns-one-at-a-time` (`R5Effects`) | `event` | partial: the returns wait for the trigger step (SLOP-2161B) |
| 610.4 | Phase out "until" an event | `gx-core::trigger` delayed phase-in (`LINK`, `DELAY`, `PHASE_ALL` on `ctx.event_a`); `DELAY` consumes the link; the phase-in is a one-shot effect: its `ONE_SHOT` row is run by `control::trigger::until` with the other returns of its event, in one batch, never placed on the stack (610.3d) | `index` | unknown; gx partial (open: 610.4c, 610.4d); the title's own part follows: scenario `phase-out-until-source-leaves-skips-untap-and-returns` |
| 610.4a | Not phased in by the untap step | `gx-core::control::phasing::untap` and `gx-core::exec::status::phase_with_attached` skip live `Delayed` `PHASE_UNTIL` records for hosts and attachments; early `PHASE_IN` cancels live `PHASE_UNTIL` delayed records via `DelayedEnd` | `check` | unknown; gx follows: `gx-core::control::phasing`; scenarios `phase-in-cancels-until-and-skips-indirect-attachments`, `an-until-phased-aura-stays-out-when-its-host-phases-in` |
| 610.4b | Event already happened (spell or activated ability) | `gx-core::exec` checks source live before phasing out | `op` | unknown; gx follows: scenario `phase-out-until-leaves-does-nothing-if-source-already-left` |
| 610.4c | Event already happened (triggered ability) | scenario harness `cr2_delayed::until` guard (source still the object, else no phase-out and no link), shared with 610.4b | `op` | not proven: the guard is the scenario harness routine, not an engine check, so a mutant there breaks the test, not the engine; no gx-front lowering emits an "until" phase-out (`return_after` refuses `LINK`/`DELAY`); gx partial: scenario a-phase-out-trigger-does-nothing-if-its-source-left-first cites it and a wrong engine that drops the guard kills it, but the guard is the harness routine, so no engine check is proven |
| 610.4d | Several phase-ins together | `control::trigger::until` runs every `ONE_SHOT` phase-in row of one event batch into one held batch (the 610.3d path); `control::phasing` is the untap step, not this | `event` | unknown; gx unproven: `control::trigger::until` runs every phase-in row of one batch into one held batch, but no DSL word or trigger observes phase-ins as simultaneous |
| 610.5 | Statics granting abilities to spells as cast | `control::cast` stage 8 "as cast" effects | `frame` | unknown; gx not-impl: no static granting abilities to spells as they are cast |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 609 and 610 | 609: 4 follows, 6 unknown; 610: 3 follows, 1 partial, 8 unknown | 610.3d: one event batch for triggers, but the moves are ordered, so a returning Aura can choose a creature returning with it. |
| Forge | none | not established | 0 citations. |
| XMage | none | not established | 2 citations of 609, 0 of 610. |
| phase.rs | none | not established | 8 citations of 609, 3 of 610. |

## Scenarios

| Scenario | Proves |
|---|---|
| Exile until the source leaves; source dies first: the card returns at once | 610.3b |
| Two exiled cards return together: an Aura cannot attach to the creature returning with it | 610.3d |
| Phased out "until" the next turn: not phased in by the untap step | 610.4a |
| Mana spent as though it were any colour pays a coloured pip | 609.4b |
| Discard three with two cards in hand: both are discarded without a choice | 609.3 |
