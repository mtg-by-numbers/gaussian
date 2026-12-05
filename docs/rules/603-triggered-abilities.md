# CR 603 Handling Triggered Abilities

Triggered abilities are `trig_index` entries matched by `act`'s observe phases
([D4](../hld/00-decisions.md)): look-back kinds against the pre-batch `trig_index`
and `chars` before the event batch is emitted, the rest after it. Matches become
trigger records in the store's pending area,
and put on the stack by `gx-core::control::trigger` in APNAP order when a
player would get priority. Mechanism: [triggered abilities](../hld/08-triggers.md);
the idle point that places them: [state-based actions](../hld/09-sba.md).
Terms: [glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 603 | Group title | none | `definition` | none |
| 603.1 | Trigger condition and effect; "when", "whenever", "at" | `gx-front::ogram` to `gx-ir::ability` trigger | `front` | follows |
| 603.1a | Target or condition limits written after the effect | `gx-compile::filter` folded into the trigger's filters | `compile` | unknown: not audited; gx follows (code read): `gx-compile::filter` folds trailing limits into the trigger filter |
| 603.1b | Several trigger conditions; "all" or "each" references | `gx-compile::routine` one entry per condition, shared routine | `compile` | unknown: not found; gx follows (code read): `gx-compile::routine` one entry per condition sharing a routine |
| 603.2 | An ability triggers when its event or state matches | `gx-core::trigger` probe and player subject (`trigger::player`, `SUBJECT_SEAT`, `control::resolve`); damage grouped by recipient triggers once per recipient of a batch with the summed amount as `ctx.event_n` (`trigger::dmgtrig`, `this::PER_RECIPIENT`); a trigger with no batch word reads an event group of one member (single-event group read, `gx-compile::layout`); `gx-front::lower::filter::set` lowers `One(EventSubject)` — the object the trigger fired for — to that same one-member event group, `gx-front::lower::arith` lowers its power, toughness or mana value (`CurrentOrLastKnown`) to the total over it, and `obj_ref` still refuses the bare reference where one object is wanted (`ControllerOf`), while `ObjectMatches` over it inside a trigger body lowers to `Cond::EventSubjectIs` (`gx-front::lower::lanes::m1_z13`, only for a one-object event; an activated ability keeps the refusal), which `gx-compile::routine::m1z_13` tests through that event group (`FOR_EACH_OBJ`, `TEST`, `MAX`: a live object as it is now, one that left its zone from the copy the group held, CR 608.2h) and refuses outside a trigger body; `gx-front::lower::players` lowers the event's player to `PlayerRef::EventSubject`, which `gx-compile::routine` reads as `ctx.event_a` in a trigger body and refuses outside one; `trigger::player` fills it from the event's own seat for a player event and from the object's controller at the event for an object event (`chars`, CR 603.10a), while a batch row names no player and is refused at compile time; "the Nth time each turn you draw or gain life" is `EventSpec::FirstEachTurn`/`EventSpec::NthEachTurn` lowered by `gx-front::lower::ability::event` to `TriggerEvent::NthEachTurn`, the inner event's row plus a `cond::TALLY_NTH` trigger-time count of the seat's `history` tally (`gx-compile::layout`, `spell::tally_nth`, read as `GET_TALLY` reads it) — one per drawn card (CR 121.2) or the points of the first gain (CR 119.9); "one or more counters are put on a permanent" is `TriggerEvent::CountersPut`, its subject read from `K::AddCounters` (`names_object`) and its counter kind from the row qualifier (`gx-view::trig_index` `counters` markers, `gx-compile::layout`); "at the beginning of the upkeep of enchanted creature's controller" is a step row with `seat::HOST_CONTROLLER`, whose step seat must be the layer-2 controller of the object the source is attached to (`trigger::program`) | `index` | partial: a silent per-line fire cap |
| 603.2a | Triggers ignore casting timing | `gx-core::trigger` probe has no timing gate | `index` | follows |
| 603.2b | "At the beginning of" a step or phase | `gx-view::trig_index` step-begin buckets | `index` | follows |
| 603.2c | Once per occurrence; "one or more" event batches fire once; "whenever A or B" is one ability per alternative, refused when one occurrence could match two (`shape:any of overlap`); a batch with a count ("whenever a player attacks with two or more creatures", `Batch { count }`) refuses `shape:batch count`: no IR event carries a count, so the attack-history cards (`gx-front/tests/attack_history.rs`) stay refused until one does | `gx-core::trigger` event-batch flag and event-batch id; `gx-front::lower::anyof` split and overlap check | `index` | follows |
| 603.2d | An ability that triggers additional times | `gx-core::trigger` repeat count from `ce` | `index` | follows |
| 603.2e | "Becomes" triggers fire only on the change | `gx-state::event` status-change events only on a real change | `event` | follows |
| 603.2f | Hidden objects do not trigger unless revealed | `gx-core::trigger` probe skips entries whose source was never public | `check` | unknown: no gate found; gx follows (code read): trigger probe only indexes battlefield sources not phased out or face down (`gx-core::trigger::siege`) |
| 603.2g | Prevented or replaced events do not trigger | `gx-core::trigger` probes run on written events only; an occurrence of 0 damage matches no damage row (`trigger::dmgtrig`) | `index` | follows |
| 603.2h | "Do this only once each turn" | `gx-core::trigger` `last_turn` stamp, kept in the store ([D1](../hld/00-decisions.md)); `gx-view::trig_index` `flags::ONCE_EACH_TURN` (one match per event batch); `gx-compile::layout::nth` marks every row the release limits (`TriggerEvent::OnceEachTurn` to `this::ONCE_EACH_TURN` on every event, draw and life gain included, never the "first time each turn" tally; a counters row its own bit) (`scenarios/603/a-dies-trigger-fires-only-once-each-turn.scn`; `gx-compile` test `nth_each_turn`) | `index` | follows |
| 603.3 | Put on the stack the next time a player would get priority | `gx-core::control::trigger` | `frame` | follows |
| 603.3a | Controller is the source's controller when it triggered | `gx-core::trigger` pending controller | `index` | partial: post-change controller |
| 603.3b | APNAP placement, each player orders their own | `gx-core::control::trigger` with the `TriggerOrder` frame | `frame` | partial: no SBA recheck between rounds |
| 603.3c | Modes chosen as it is put on the stack | `gx-core::control::trigger::targets` mode stage (`MODE_PC`, listing only modes whose targets exist), beside `gx-core::control::cast`'s for spells | `frame` | follows |
| 603.3d | The rest is like casting; no legal target removes it | `gx-core::control::cast` target stage | `frame` | follows |
| 603.4 | Intervening "if": checked at trigger and at resolution | `gx-core::trigger` condition at probe; `control::resolve` recheck; a negated object test compiles into the filter, so a gone object fails it at resolution as at trigger time; a life total (the controller's, or the event's seat's) or a total power compared with a number is a row condition of its own (`cond::LIFE`, `cond::EVENT_LIFE`, `cond::SUM_POWER_AT_LEAST`); a count of what the event's player owns ("if that player has two or fewer cards in hand") is `cond::EVENT_COUNT`, its filter's "you" that player, on a step, draw or life event (`gx-compile::routine::flow::count_set`; scenario `an-intervening-if-counts-the-cards-in-that-players-hand`); an opponent with more life, or with more objects passing a filter (each seat read as the filter's "you"), than the controller is `cond::OPP_MORE_LIFE` or `OPP_MORE_COUNT`, and controlling the object with the greatest mana value among a set, ties included, is `cond::HIGHEST_OF` (`gx-core::trigger::cond::compare`; `gx-compile::routine::players` compiles the same tests as seat and object loops for the resolution recheck, and a count of the opponents with more as an amount; lowered by `gx-front::lower::lanes::m1_l17`; scenarios `if-an-opponent-has-more-life` and `if-you-control-the-highest-mana-value-artifact` prove the trigger-time test, the resolution loops are covered by compile tests only); "if it had counters on it" for a permanent that left is `cond::SUBJECT_HAD_COUNTERS` (`gx-front::lower::lanes::m1_l22` lowers the `ObjectMatches` of the event subject to `Cond::SubjectHadCounters`, `gx-compile::routine::flow` writes the row condition on a look-back that moves its subject and nothing at resolution, since the subject as it last existed never changes; `gx-core::trigger::cond` reads the counter cells of the object while the batch is unwritten; scenario `if-the-creature-that-left-had-counters`); "enters during the declare attackers step" is a fact of the event, tested when it occurs and never on resolution: `gx-front::lower::lanes::m1_z8` lowers a `Filtered` event with the `DeclareAttackers` window to a leading `Intervening(OnEvent(DuringStep))`, `gx-compile::routine::flow` folds it into the row's `cond::STEP` (the step's id), read by `gx-core::trigger::cond` against the turn plan's current step (scenario `a-trigger-on-entering-fires-only-in-the-declare-attackers-step`; a `DuringStep` inside a routine `If` stays refused `engine:condition not built`); "if you're the monarch" is `cond::MONARCH`, the controller's designation bit when the event occurs (`gx-core::trigger::cond`, compiled by `gx-compile::routine::flow::cmps::monarch` from the `Cond::Monarch` that `gx-front::lower::lanes::m1_l17` lowers; scenario `an-upkeep-trigger-without-the-monarchy-does-not-trigger`), and again on resolution by a `GET` of `prop::MONARCH` (scenario `losing-the-monarchy-before-resolution-does-nothing`, CR 608.2a) | `check` | follows |
| 603.5 | Optional effects: the choice is made at resolution | `gx-core::control::resolve` may choice | `decision` | follows |
| 603.6 | Zone-change triggers | `gx-view::trig_index` zone-move buckets by destination | `index` | follows |
| 603.6a | Enters-the-battlefield triggers | `gx-view::trig_index` to-battlefield bucket, after write | `index` | partial: event batch entries timing |
| 603.6b | Characteristic effects apply as it enters | `gx-view::chars` refreshed before the after-write probe | `view` | follows |
| 603.6c | Leaves-the-battlefield triggers | `gx-view::trig_index` look-back flag | `index` | follows |
| 603.6d | "Enters with" and "as enters" are static, not triggers | `gx-front::lower::enter` (`EventChange::SetTapped`, `EventChange::AddCounters`) to `gx-compile::keyword` replacement entries, applied in the entering move by `gx-core::act::entering` | `compile` | follows; gx follows: `gx-front::lower::enter` entry rows applied by `gx-core::act::entering`; scenarios enters-tapped-with-counters-is-static-text-not-a-trigger |
| 603.6e | Aura triggers on the enchanted permanent leaving | `gx-view::trig_index` look-back entry with the attached-to filter; "return this" after the host left reads the Aura's own card: `gx-front::lower::lanes::m1_l19` lowers `AuraAfterEnchantedLeft` (and the object a dying source's own event made) to `ObjRef::SourceBecame`, which `gx-compile::routine::follow` finds as the graveyard card passing the `SOURCE_CARD` atom, so an Aura exiled instead is not found | `index` | unknown; gx follows: scenarios `attached-to-trigger-subject-filter` (Aura dies-from-attached) via `gx-view::trig_index` attached filter and `a-dies-trigger-finds-the-card-in-the-graveyard` (the card returns to hand; one exiled first stays) |
| 603.7 | Delayed triggered abilities | `gx-core::exec` `DELAY` op | `op` | follows |
| 603.7a | Created during resolution only | `gx-core::exec` `DELAY` op legal only in routines that resolve | `op` | follows |
| 603.7b | Triggers once unless it has a stated duration | `gx-view::trig_index` once flag | `index` | follows |
| 603.7c | Still affects the object across characteristic changes | `gx-state::store` ObjRef incarnation | `table` | partial: new-object check on some bodies |
| 603.7d | A spell's delayed trigger: source the spell, its controller | `gx-core::exec` `DELAY` copies source and controller | `op` | follows |
| 603.7e | An ability's delayed trigger: same source and controller | `gx-core::exec` `DELAY` copies source and controller | `op` | follows |
| 603.7f | Created by a static's replacement: controller of the static | `gx-core::replace` `DELAY` inside a replacement routine | `op` | unknown: not verified; gx not-impl: DELAY is made only by resolving abilities, not by a static's replacement |
| 603.7g | Created by a static allowing an action: that player | `gx-core::exec` `DELAY` with the acting seat | `op` | unknown: not audited; gx not-impl: no delayed trigger created by a static allowing an action |
| 603.7h | Delayed trigger on the creating ability resolving | `gx-view::trig_index` resolve bucket with the ability's ObjRef | `index` | unknown: not traced; gx follows: `gx-core::exec::delay` DELAY; scenario `an-ability-creates-a-delayed-trigger-for-its-controller` |
| 603.8 | State triggers: once, not again while on the stack | `gx-view::trig_index` state bucket; `on_stack` flag kept in the store ([D1](../hld/00-decisions.md)); `PopStack` of an ability copy leaves the mark set | `index` | follows: `scenarios/603/a-state-trigger-waits-once-on-the-stack.scn`, `scenarios/603/a-copy-of-a-state-trigger-does-not-free-the-original.scn`, `gx-core/tests/trigger_fixes.rs` |
| 603.9 | Triggers on a player losing the game | `gx-view::trig_index` player-loses bucket | `index` | follows |
| 603.10 | Normally the state after the event is checked | `gx-core::trigger` after-write probe | `index` | follows |
| 603.10a | Leaving, sacrifice and similar triggers look back | `gx-core::trigger` look-back probe with LKI; the leaving object's counters are read by `cond::SUBJECT_HAD_COUNTERS` (scenario `if-the-creature-that-left-had-counters`); `gx_prog::filter::atom::SOURCE_CARD` names the card the source became in its new zone (CR 400.7: "not the card this became"); "when this dies or is put into exile from the battlefield, ... her" reads that card in the graveyard or in exile, by the zone its event names (`gx-compile::routine::follow::became_in`; the release's cards of that shape still refuse `shape:library position`, "third from the top"); a card put into a graveyard from a library (milled) is heard in the graveyard bucket and its row tests the card as it was in the library (`gx-compile::layout::from_library`, scenario `a-milled-card-triggers-a-library-to-graveyard-watcher`) | `index` | partial: some modes only |
| 603.10b | Phasing-out triggers look back | `gx-core::trigger` look-back probe | `index` | follows |
| 603.10c | Becomes-unattached triggers look back | `gx-view::trig_index` indexes `On::Unattached` on `ZoneMove`, `Unattach`, and host-change `Attach` (all three look back, a delayed record of one too); `gx-core::trigger` look-back probe captures pre-batch host LKI, for a "one or more" trigger's every member whichever of the three entries matched (CR 603.2c), and for a delayed record naming the object | `index` | follows: `gx-core/tests/unattached_group.rs` |
| 603.10d | Control-loss triggers look back | `gx-core::trigger` look-back probe | `index` | deviates: original controller unread |
| 603.10e | Spell-countered triggers look back | `gx-core::trigger::program` `On::Countered` (look-back entry on the four `To*` zone classes of `gx-view::trig_index::zone_classes`; a spell on the stack lists its own "when this spell is countered" row, `gx-view::trig_index::stack_rows`; `a-countered-spell-triggers-wherever-it-goes`, `a-spell-triggers-when-it-is-countered`) | `index` | follows: `gx-front::lower::lanes::core_trig` lowers "whenever a spell you cast is countered" (`Cast { by }`) and "when this spell is countered" (`Source`, `SameObject` of it) to `TriggerEvent::Countered`; a spell removed for an illegal target (CR 608.2b) or a copy is not countered |
| 603.10f | Player-loses triggers look back | `gx-core::trigger` look-back probe | `index` | follows |
| 603.10g | Planeswalking-away triggers look back | `gx-core::trigger` look-back probe | `index` | follows |
| 603.11 | A static ability linked to triggered abilities | `gx-compile::routine` linked-ability id shared by the pair | `compile` | unknown: not audited; gx follows (code read): linked statics read through `gx-core::control::resolve::linked` |
| 603.12 | Reflexive triggered abilities | `gx-core::exec` `REFLEX` op appends to the pending area | `op` | partial: granted bodies inline |
| 603.12a | A reflexive trigger fires once per resolution | `gx-core::exec` `REFLEX` op guarded per resolution | `op` | unknown: not traced; gx follows: scenario `a-reflexive-trigger-triggers-once-per-event`; `gx-core::exec::delay` REFLEX |

## How the reference engines do it

```mermaid
xychart-beta
  title "CR 603: rule ids (of 48) each engine's source names"
  x-axis ["gorge rows", "phase.rs cites", "XMage cites", "Forge cites"]
  y-axis "rule ids" 0 --> 48
  bar [47, 38, 20, 7]
```

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`checkTriggersNow`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_match.go#L1037), [`putTriggersOnStack`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigger_queue.go#L101) | follows 27, partial 8, deviates 1, not-impl 1, unknown 10 | Coverage rows; look-back walks an observer over a pre-departure copy of the game. 603.10d deviates; 603.10e unimplemented. |
| Forge | [`TriggerHandler.canRunTrigger`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/TriggerHandler.java#L384), [`MagicStack.addAllTriggeredAbilitiesToStack`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java#L825) | 603.3b correct; 603.8 correct; others not established | Players taken in turn order from the active player each order their own triggers. An `Always` (state) trigger already on the stack does not trigger again. |
| XMage | [`TriggeredAbilities.checkTrigger`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilities.java#L220), [`TriggeredAbilityImpl`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/TriggeredAbilityImpl.java#L260) | 603.4 correct; 603.3b correct; 603.10a partial | The intervening "if" is checked at trigger and at resolution. Leaves-the-battlefield triggers read the battlefield LKI for controller and face-down status; other look-back kinds are per-ability code. |
| phase.rs | [`candidates_for_event`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_index.rs#L1215) | not established beyond the index | The index is sound by over-approximation; its comment records a stale-entry defect contained only on the trigger path. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 12 rows</summary>

| Scenario | Proves |
|---|---|
| Board wipe with a "whenever another creature dies" creature among the dead | 603.10a, 603.6c |
| AP and NAP both with two upkeep triggers | 603.3b |
| Intervening "if" false at resolution | 603.4 |
| Delayed "return it at end step" after the object blinked | 603.7c |
| State trigger with a condition that stays true | 603.8 |
| Copy of a state trigger leaving the stack leaves the original's mark set (`scenarios/603/a-copy-of-a-state-trigger-does-not-free-the-original.scn`) | 603.8, 707.10 |
| "Do this only once each turn" with two events in a turn | 603.2h |
| Trigger whose only targets became illegal | 603.3d |
| Reflexive "when you do" after an optional payment | 603.12, 603.12a |
| Control-loss trigger read with the original controller | 603.10d |
| A landfall trigger asks whether the entering land is a Plains: a Plains and a land made a Plains gain 3, a Forest 1, and a Plains that bounced itself in response is still read as a Plains from its held copy (`scenarios/603/a-landfall-trigger-asks-whether-the-land-was-a-plains.scn`) | 603.2, 608.2h |
| An enters trigger gains life equal to the entering creature's toughness, read through the one-member event group (`scenarios/608/a-trigger-reads-the-entering-creatures-toughness.scn`) | 603.2, 608.2h |
| "The second card you draw each turn" fires on the second card of a draw two, not the third, and again next turn (`scenarios/603/second-card-drawn-each-turn.scn`), and "the first time you gain life each turn" on the first gain only (`scenarios/603/first-life-gain-each-turn.scn`) | 603.2 |

</details>
