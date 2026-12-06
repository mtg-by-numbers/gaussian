# CR 608 Resolving Spells and Abilities

Resolution is the `Resolve{obj, pc, regs}` frame in
`gx-core::control::resolve`, pushed when all players pass with an object on
the stack. It rechecks the intervening "if" and every target first, then
runs the routine's ops in order; ops read `chars` for live objects and LKI
for stale ObjRefs, so 608.2h is a property of operand resolution, not of each
effect. Mechanism: [casting, activating and resolving](../hld/05-cast-resolve.md#algorithms).
Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  P[all passed] --> R0{intervening if true?}
  R0 -- no --> GONE[removed, no effect]
  R0 -- yes --> R1{any target legal?}
  R1 -- no --> GONE
  R1 -- yes --> RUN[run ops in order]
  RUN -->|choice| CH[Choose frame]
  CH --> RUN
  RUN --> FIN{what resolved?}
  FIN -- instant or sorcery --> GY[ZoneMove to graveyard]
  FIN -- ability --> POP[PopStack]
  FIN -- permanent spell --> BF[ZoneMove to battlefield]
  GY & POP & BF --> EV[(trig_index)]
```

Stage 0 of `Resolve` tests the intervening if (608.2a) and stage 1 re-tests every
target ObjRef and filter. Ops run in order under the pc register, skipping dead
targets (608.2b, 608.2c), with a `Choose` frame for each choice (608.2d). Instants
and sorceries go to the graveyard and abilities pop (608.2n), permanent spells enter
the battlefield (608.3), and the move is matched by `trig_index` (608.2p).

| Facet | Read | Written |
|---|---|---|
| `ZONE`, `CHARS_*` of targets, LKI | stage 1 | none |
| `STACK` | frame | `ZoneMove`, `PopStack` |
| per op | the routine's read-set | the routine's write-set |

Cost per transition: one ObjRef check and one filter test per target, then
the routine's ops. LKI is a fixed pool in the store; no allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 608 | Group title | none | `definition` | none |
| 608.1 | The top object resolves when all pass in succession | `gx-core::control::priority` pushes `Resolve` | `frame` | follows |
| 608.2 | Steps for an instant, sorcery or ability | `gx-core::control::resolve` | `frame` | follows |
| 608.2a | Intervening "if" rechecked | `control::resolve` stage 0; a real card's intervening "if" is re-tested at the head of its routine (`gx-compile::routine::flow`; "if you're the monarch": scenario `losing-the-monarchy-before-resolution-does-nothing`) | `check` | follows |
| 608.2b | Targets rechecked; all illegal means no resolution; illegal ones are unaffected | `control::resolve` stage 1; `gx-core::target`; `exec::choice` skips `CHOOSE_OBJ` on dead registers; a condition or loop guard that reads one is dead, so `gx-compile::routine::flow` jumps over the guarded effect and `routine::guards` skips the loop body; a target filter that compares with a computed value (a count, the source's power or mana value, the greatest value over battlefield permanents, the controller's life) reads it again at the recheck, once per scan (`gx-core::filter_cx::read`, from `gx-compile::filter::operand_read`; a source that left is read through its last known information, 113.7a); the total over a trigger's event group is refused (`engine:filter number`) because a pending trigger is checked for a target before its stack object holds the group | `check` | partial: protection read from the live source, not LKI; a trigger target filter reading its event group's total is refused (follow-up FILT-6b) |
| 608.2c | Instructions followed in order, replacements may change them; a for-each-player instruction runs its body at each player in turn | `gx-core::exec` `pc` walk; `FOR_EACH_SEAT` with the bound player a seat register (`gx-compile::routine::players`); an instruction that reads the tokens the one before it made ("put X +1/+1 counters on it", "they gain haste") reads the set `COLLECT_NEXT` filled (`gx-compile::routine::created`); "for each creature sacrificed (destroyed) this way" counts the set register the move left, `COUNT_SET` over `ObjSet::Moved(i)` (`gx-compile::routine::sacrifice`, a destroy a later count reads goes through `MOVE_SET` cause destroy; the front resolves the release's result id to the mover's effect index in `gx-front::lower::lanes::m1_thisway`, CR 400.7j); "the life lost (cards drawn) this way" is `Expr::Performed(i)`, the difference of every seat's life total (the cards in every hand) read before and after effect `i` (`gx-compile::routine::arith`, CR 119.3, 121.1; `scenarios/700/devotion-drain-gains-what-was-lost.scn`, `PerformedReadsPlanned`; `scenarios/121/a-draw-for-each-card-drawn-this-way.scn`, `DrawReadsPlanned`); "if none of those creatures attacked you" is a `COUNT` of the attackers that attacked the controller (`ObjectSet::Matching` of `Attacking` over a zone, `gx-front::lower::lanes::m1_z12`) compared with zero, then the draw (`gx-front/tests/attack_history.rs`, `gx-compile/tests/attack_history.rs`; no scenario cites 608.2c for it: the scenario's routine is hand-assembled) | `op` | follows |
| 608.2d | Choices made on resolution; a choice between instruction lists ("choose one: A or B") is one decision offering the lists as numbered options, with "neither" last when the choice is optional | `gx-core::control::choose` (`OPTION` kind, `CHOOSE_VALUE dst, #(OPTION_BASE + n)`; "choose a creature type" is `CHOOSE_VALUE dst, #CHOICE_TYPE`, a `TYPE` choice kept on the resolving object (607.2); `CHOOSE_HAND` poses an `OBJECT` choice at the chooser's own hand, its `HAND_ZONE` flag, with `min` 0 so "you may" offers `DONE` at once, `choose/object.rs`); `gx-front::lower::flow` (`ChooseOne`) and `gx-compile::routine::flow`; "choose a permanent you control, then return it to its owner's hand" (`ChooseObjects` + `Move`) lowers in `gx-front::lower::lanes::m1_t15` to `Effect::ChooseMove` and compiles in `gx-compile::routine::sacrifice` to `CHOOSE_OBJ` + `MOVE_SET` (crate tests `choose_move`); "you may put a land card from your hand onto the battlefield" lowers there to `Effect::PutFromHand` and compiles in `gx-compile::routine::put_from_hand` to `CHOOSE_HAND` + a `PUT_ONTO_BATTLEFIELD` batch (crate tests `put_from_hand`, scenario `a-card-put-from-a-hand-onto-the-battlefield-enters-tapped`); "sacrifice any number of other permanents" (`Sacrifice { choose: AnyNumber }`, the controller only) lowers in `gx-front::lower::sacrifice` to `Effect::SacrificeAny` (the judge's `Count::AnyNumber` exemption is `gx-front::lower::lanes::m1_t15`) and compiles in `gx-compile::routine::sacrifice_any` to one `CHOOSE_MAY` per permanent the controller controls (zero chosen is legal) and one `MOVE_SET` (crate tests `sweep_m1t15`, scenario `sacrifice-any-number-then-draw-that-many`; mutant `SacrificeAnyTakesAll`); "the colour of your choice" (`ChooseValue` of a colour by the controller, then the instructions that name it) lowers in `gx-front::lower::lanes::sb_colour` to `Effect::ChooseAmong` of five lists, W U B R G, and compiles in `gx-compile::routine::choose_among` to one five-option `CHOOSE_VALUE` (crate tests `sb_colour`, `choose_among`; scenario `a-real-spell-grants-protection-from-the-colour-chosen-as-it-resolves`; mutant `ChosenColourIsWhite`); "search for up to two basic land cards, put one onto the battlefield tapped and the other into your hand" (a `ChooseObjects` of `k` of the found cards, then a `Move` of each part) lowers in `gx-front::lower::lanes::sb_split` to `Library::SplitFound` and compiles in `gx-compile::routine::library` to a look's `SEARCH` of `k` among the found cards, then the two puts (scenarios `a-real-search-puts-one-found-land-onto-the-battlefield-and-the-other-into-hand`, `a-real-search-that-finds-one-land-puts-it-onto-the-battlefield`; mutants `SplitFoundTakesAll`, `SplitFoundRestToGraveyard`, `SplitFoundSwapped`, and `MayForced` through `split-found-choice-skipped`); other `ChooseObjects` shapes (a graveyard, a library, a count past one, a chooser who is not you) stay refused | `decision` | follows |
| 608.2e | Multi-step actions over several players or objects | `gx-core::exec` per-step loops in routine order | `op` | deviates: a single line over several players moves as one event |
| 608.2f | Actions on several players in APNAP order | `gx-core::exec` `ForEachPlayer` starts at the active player | `op` | follows: a batch is simultaneous (APNAP start still the controller); a set that names its members ("destroy target creature and target land") is one batch of single-object arms (`gx-compile::routine::members`) |
| 608.2g | Mana abilities before paying mana during resolution; spells cast during resolution follow 601.2 with no priority, and several may be cast in the order the player picks (the order clause added at the 2026-11-06 pin) | `PAY_COST` opens the mana window; `gx-core::exec::sets` `cast` and `gx-compile::effects` push a nested `Cast` frame for a spell (without paying mana when `FREE`, CR 118.9), one spell chosen by its caster: `cast_flag::ONE` prunes the set to the castable candidates and a `Choose` of kind `SET` asks which one (CR 608.2d), the others staying where they are; a card with two or more castable faces (a split card's halves, an Adventure, a modal card's back face) is cast as the face its caster picks from `cast::face_options` (`kind::OPTION`, `gx-core::control::resolve::begin_cast`); an op asks once for a card, and the `Resolve` frame refuses the same request repeated past `CAST_REPEAT_LIMIT` in one transition (`ExecError::CastRepeat`, `crates/gx-core/tests/hidden_cast_refused.rs`) | `decision` | follows; order choice unknown: not located |
| 608.2h | Game information read when needed; LKI for objects gone | `gx-core::exec` operand resolution (`chars` or LKI), `gx-core::act::held_source_lki`, `gx-core::trigger::dmgtrig`, `gx-core::target::stack_colours`, a target the resolving routine moves has its last known information captured into the `Resolve` frame's LKI tail by `TargetLki` before the move (`gx-core::act::lki::target`), a stale target ref reads it, and compiled routines copy each read target at pc 0 and read through the copy of the original ref (`gx-compile::routine::targets::info_mask`); `gx-compile::routine::damage` `DamageFrom` source snapshot; a routine filter (a search, a choice, a set) that compares with a count, the source's power or the greatest value computes it once into a register before the op (`gx-compile::routine::operand`, `filter::operand_reg`) and the op copies the register into the filter context (`gx-core::filter_cx::regs`; a dead register fails its atom, 608.2b; scenario `a-search-reads-a-count-once`); a paid object's number in such a filter is refused (`compile:paid object`) until the paid-object carrier exists; "tap enchanted creature" (`ObjRef::AttachedToSourceLki`, `Tap` only) compiles in `gx-compile::routine::guards::tap_host_lki` to `GET .., ctx.self, #ATTACHED` then `TAP`, which reads the object the source is attached to or, once it left, the one its held last-known row names; the release's `AttachedToCurrentOrLastKnown(Source)` now lowers everywhere (`gx-front::lower::filter::obj_ref`) and every object operand of it is the same `GET` (`gx-compile::routine::guards::host_lki`; a batch or a property read still refuses by name) (crate tests `sweep_m1t15`; real-card scenarios `tap-the-enchanted-creature-as-the-aura-enters`, `tap-the-enchanted-creature-after-the-aura-left`, `an-aura-sacrificed-to-its-own-ability-pumps-the-creature-it-was-on`; mutant `AttachedLkiReadsCurrentOnly`, compile toggle `AttachedLkiNamesSource`); "that creature's toughness" (power, mana value) after one player's sacrifice of one (`Expr::Sum` over `ObjSet::Moved`, `gx-front::lower::arith`) is read between the choice and the move (`gx-compile::routine::sacrifice::capture`; real-card scenarios `a-real-spell-gains-the-sacrificed-creatures-toughness`, `a-real-spell-gains-nothing-when-no-creature-is-sacrificed`; compile toggle `SacrificedReadAfterMove`) | `op` | partial: the copy lacks spilled characteristics (follow-up TLKI-f) and a read of an illegal target gives no value (follow-up TLKI-e); the register path (`gx-compile::routine::operand`, `gx-core::filter_cx::regs`) is tested through the compiler, the engine and `scenarios/608/a-search-reads-a-count-once.scn`; no scenario plays a real card through it yet |
| 608.2i | Look-back effects read earlier states | `gx-state::store` turn history counters (`CAST_TALLY` and kin); "each creature that attacked you this combat" reads the declared-defender record the declaration wrote (`gx-core::control::combat::declared`), which a creature removed from combat keeps, so it is counted although it no longer meets "attacking" (lowered by `gx-front::lower::lanes::m1_z12` to `Filter::AttackedControllerThisCombat`, compiled in `gx-compile::filter::relation`; scenario `a-creature-that-attacked-you-still-did-after-it-left-combat`, mutant `AttackedClearedOnRemoval`) | `table` | follows |
| 608.2j | A referenced characteristic is checked alone | `gx-compile::filter` single-facet test: a colour word lowers (`gx-front::lower::filter::colour`) to `Filter::Colour`, one signature bit, and a sweep tests it in `gx-core::exec::each` whatever other colours the object has (scenario `a-colour-filter-checks-only-that-colour`, mutant `ColourTestReadsRelated`) | `filter` | follows |
| 608.2k | An untargeted object referred to by the cost or trigger condition | `Cast` stage 7 stores paid ObjRefs in the stack object's registers; a trigger's event group holds the objects its event named and a resolving routine acts on them without testing their characteristics again (`gx-core::exec::each` `group_member_passes`; "that creature" lowers to `ObjSet::EventGroup` in `gx-front::lower::filter` and compiles in `gx-compile::routine`; scenario `a-trigger-object-is-still-acted-on-after-it-stops-being-a-creature`, mutant `GroupMemberRechecksType`) | `op` | follows |
| 608.2m | A spell that leaves the stack mid-resolution still finishes | `control::resolve` keeps running after `ZoneMove` of `obj` | `frame` | follows |
| 608.2n | Instant or sorcery to graveyard; ability removed | `control::resolve` final stage | `event` | follows |
| 608.2p | "When this resolves" triggers after all steps | `gx-state::event` `PopStack`, matched by `trig_index` | `event` | not-impl: no resolve matcher; needs a new trigger event kind (protected `event.rs`, `events.toml`) |
| 608.3 | Steps for a permanent spell | `control::resolve` permanent path | `frame` | follows |
| 608.3a | No targets: it enters under its controller | `ZoneMove` stack to battlefield | `event` | follows |
| 608.3b | With a target: recheck, then enter or fail | stage 1, then `ZoneMove` | `check` | follows |
| 608.3c | An Aura spell enters attached to its target | `ZoneMove` plus `Attach` in one event batch | `event` | follows |
| 608.3d | A mutating spell merges | `control::resolve` merge path ([copies, faces and merged permanents](../hld/11-copy-faces.md)) | `frame` | follows |
| 608.3e | A permanent spell that cannot enter goes to the graveyard | `control::resolve` fallback `ZoneMove` | `event` | follows |
| 608.3f | A copy of a permanent spell becomes a token | `ZoneMove` with the token flag | `event` | follows |
| 608.3g | A static on the stack that makes a delayed trigger | `gx-core::trigger` delayed trigger created at resolution | `index` | follows |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows for 608 | partial: 19 follows, 3 partial, 1 deviates, 1 not-impl | 608.2b reads protection from the live source; 608.2f starts at the controller, not the active player; 608.2p has no matcher. |
| Forge | [`MagicStack.hasFizzled`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/zone/MagicStack.java#L704) | 608.2b correct | Each card target must still match its game timestamp (a new object fails) and pass `canTarget`; illegal targets are dropped, and the spell fizzles only if none remain, sub-abilities included. |
| XMage | [`Spell.resolve`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/stack/Spell.java#L272) | 608.2b correct at the read depth | Tests `stillLegal` per selected mode ([L453](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/stack/Spell.java#L453)) and resolves the modes whose targets remain. |
| phase.rs | [`resolve_top`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/stack.rs#L2362) | not established | Cites 608.2b, 608.2c, 608.2h and 608.2n inside `resolve_top`; behaviour not traced. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Two-target spell, one target gains protection: the other is still affected | 608.2b |
| Sacrificed source's power read for damage after it left: LKI | 608.2h |
| "Each player sacrifices a creature" in a four-seat game: choices in APNAP order | 608.2f, 608.2e |
| An Aura spell whose target became illegal goes to the graveyard | 608.3b, 608.3e |
| "When this spell resolves" trigger | 608.2p |
| A resolution casts one card from hand without paying its mana cost, the one its controller chooses when two are castable | 608.2g, 118.9 |

</details>
