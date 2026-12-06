# CR 702 (zone group) Activated Keywords and Cast-From-Zone Permissions

Twenty-one keywords grant an activated ability, a permission to cast from a
zone other than the hand, or a replacement that moves the card into such a
zone. All of them compile to ordinary activated abilities, cast permissions
read by `cast_cand`, triggers and replacements: none needs a frame of its
own. What they share is a zone mask: the ability or permission exists only
while the card is in a given zone. Design:
[casting, activating and resolving](../hld/05-cast-resolve.md),
[triggered abilities](../hld/08-triggers.md),
[replacement and prevention](../hld/07-replacement.md). Terms:
[glossary](../glossary.md).

## Mechanism

```mermaid
flowchart TB
  IR[keyword in IR] --> CO["gx-compile::keyword"]
  CO --> AA["activated ability with a zone mask<br/>hand: cycling, transmute, forecast, ninjutsu, reinforce<br/>graveyard: unearth, scavenge<br/>battlefield: equip, fortify, level up, aura swap, transfigure"]
  CO --> CP["cast permission with a zone mask<br/>graveyard: flashback, retrace; exile: madness, suspend, rebound<br/>timing: flash"]
  CO --> RP["replacement<br/>flashback exile, madness discard, dredge draw, rebound"]
  CO --> TR["trigger<br/>recover, miracle, suspend, rebound"]
  AA & CP --> CC["cast_cand: per zone, refreshed when ZONE is dirty"]
  RP --> RI[repl_index]
  TR --> TI[trig_index]
```

| Facet | Read | Written |
|---|---|---|
| `ZONE` | yes: the zone mask | no |
| `COUNTERS` (suspend, level up) | yes | by the routines |
| `HISTORY` (first card drawn, cast from hand) | yes | draw and cast events |

Cost per transition: `cast_cand` refreshes a card's entries only when its
`ZONE` or a read facet is dirty. No allocation.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md): sig bit, abilities, statics, replacements, checks, cast options, instances (`independent` or `redundant`, CR 113.2c) and events. A check named here as `AttackForbid`, `BlockForbid` or `TargetForbid` is the kind of the contract's named check (for flying, `BLOCK_EVASION_FLYING` is a `BlockForbid`).

<!-- main-table -->
| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Equip (702.6) | an activated ability, sorcery timing, "attach to target creature you control"; variants change the target filter | [`EQUIP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L72) | [`EquipAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EquipAbility.java) |
| Flash (702.8) | a timing permission: cast any time you could cast an instant | [`FLASH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L87) | [`FlashAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FlashAbility.java) |
| Cycling (702.29) | an activated ability that works only in hand: pay, discard this card, draw; typecycling searches instead | [`CYCLING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L46) | [`CyclingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CyclingAbility.java) |
| Flashback (702.34) | a cast permission from the graveyard with an alternative cost, plus a replacement exiling it instead of any other zone change | [`FLASHBACK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L88) | [`FlashbackAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FlashbackAbility.java) |
| Madness (702.35) | a replacement (discard to exile), a trigger, and a cast permission from exile with the madness cost | [`MADNESS`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L121) | [`MadnessAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MadnessAbility.java) |
| Ninjutsu (702.49) | an activated ability from hand: return an unblocked attacker, put this onto the battlefield tapped and attacking | [`NINJUTSU`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L136) | [`NinjutsuAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/NinjutsuAbility.java) |
| Dredge (702.52) | a replacement of a draw: mill N and return this card instead | [`DREDGE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L63) | [`DredgeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DredgeAbility.java) |
| Transmute (702.53) | an activated ability from hand, sorcery timing: search for a card with the same mana value | [`TRANSMUTE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L197) | [`TransmuteAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/TransmuteAbility.java) |
| Forecast (702.57) | an activated ability from hand, only in its owner’s upkeep, once per turn, revealing the card | none | [`ForecastAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ForecastAbility.java) |
| Recover (702.59) | a trigger from the graveyard when a creature goes there: pay or exile this | [`RECOVER`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L158) | [`RecoverAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RecoverAbility.java) |
| Suspend (702.62) | a special action from hand (exile with time counters), an upkeep trigger removing a counter, and a trigger casting it without paying when the last is removed | [`SUSPEND`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L190) | [`SuspendAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SuspendAbility.java) |
| Aura Swap (702.65) | an activated ability: exchange this Aura with an Aura card in hand | [`AURA_SWAP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L20) | [`AuraSwapAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AuraSwapAbility.java) |
| Fortify (702.67) | an activated ability, sorcery timing, "attach to target land you control" | [`FORTIFY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L92) | [`FortifyAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FortifyAbility.java) |
| Transfigure (702.71) | an activated ability, sorcery timing: sacrifice, search for a creature with the same mana value | [`TRANSFIGURE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L196) | none |
| Reinforce (702.77) | an activated ability from hand: discard, put +1/+1 counters on a creature | [`REINFORCE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L161) | [`ReinforceAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ReinforceAbility.java) |
| Retrace (702.81) | a cast permission from the graveyard with an additional cost of discarding a land | [`RETRACE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L164) | [`RetraceAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RetraceAbility.java) |
| Unearth (702.84) | an activated ability from the graveyard, sorcery timing: return with haste, exile at end step or when it would leave | [`UNEARTH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L203) | [`UnearthAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/UnearthAbility.java) |
| Level Up (702.87) | an activated ability, sorcery timing: add a level counter; level bands are statics conditioned on counters | [`LEVEL_UP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L117) | [`LevelUpAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/LevelUpAbility.java) |
| Rebound (702.88) | a replacement (resolving from hand: exile instead of graveyard) plus a delayed upkeep trigger to cast it free | [`REBOUND`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L157) | [`ReboundAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ReboundAbility.java) |
| Miracle (702.94) | a static on the first card drawn in a turn: reveal, trigger, cast for the miracle cost | [`MIRACLE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L127) | [`MiracleAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MiracleAbility.java) |
| Scavenge (702.97) | an activated ability from the graveyard, sorcery timing: exile it, counters equal to its power | [`SCAVENGE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L168) | [`ScavengeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ScavengeAbility.java) |

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

<details>
<summary>Rule map, every rule id to its home: 29 rows</summary>

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.6-702.6b | Equip: attach to a creature you control, sorcery speed | `gx-core::control::activate` activated ability with sorcery timing; `Attach` op | `op` | follows; gx follows (1 scn) |
| 702.6c | Equip: quality restriction on legal targets binds only that equip ability | `gx-core::control::activate` target filter (`gx_prog::filter::Filter` supertype test); scenario word `equip MANA [legendary]` (`an-equip-restriction-binds-only-its-own-ability`, mutant `EquipRestrictionShared`) | `op` | follows; gx partial: scenario words only; no real face with two equip abilities or a restricted equip lowers (IR `Keyword::Equip` has no restriction) |
| 702.6d | Equip: multiple equip abilities on one permanent may each be activated | `gx-core::control::activate` one ability row per equip ability; scenario word `equip MANA [legendary]` (`an-equipment-with-two-equip-abilities-activates-each-on-its-own`, `an-equip-restriction-binds-only-its-own-ability`; mutants `EquipFirstOnly`, `EquipRestrictionShared`) | `op` | follows; gx partial: scenario words only; no real face with two equip abilities or a restricted equip lowers (IR `Keyword::Equip` has no restriction) |
| 702.6e | Equip planeswalker: attach to a planeswalker you control as though it were a creature | `gx-core::control::activate` activated ability with sorcery timing; `Attach` op | `op` | follows; gx unbuilt |
| 702.8-702.8b | Flash: cast at instant speed | `gx-view::cast_cand` timing test | `check` | follows; gx follows (2 scn) |
| 702.29-702.29b | Cycling: activated from hand; the ability exists in every zone | `gx-core::control::activate::hand` lists the abilities `Program::hand_abilities` names for a card in the seat's own hand and `activate::ready_in` gates `ab.zone` to hand (the row's `zone` is hand); the compile refuses one without a discard of the source, so no battlefield permanent pays it (702.29a, 113.6b, 113.6j; 702.29a scenario-proven via `cycling MANA`, 702.29b "exists in every zone" predicate not yet wired) | `view` | follows; gx follows (1 scn) |
| 702.29c-702.29d | Cycling: "when you cycle" and "cycles or discards" triggers | the ability row's cycling bit (`gx_compile::cycling::CYCLING` in `zone`) names a discard paid as cycling's cost, and the cost stage marks that discard with `emit::CYCLED` (`ZoneMove` flags bit 2, cause `Discard`); `gx-core::trigger::program` hears it as a `ZoneMove` cause Discard in one event batch: an `On::Discard` row triggers once for the card, and one with `this::CYCLE` ("when you cycle this card") also needs `CYCLED`; that row works from its owner's graveyard, where `trig_index` lists a card newly put there. Scenario words `discard`, `opponent-discards` and `cycle` (scenarios `cycling-this-card-triggers-only-when-it-is-cycled`, `a-cycled-card-triggers-a-cycles-or-discards-watcher-once`, `a-plain-discard-triggers-the-discard-watchers-once-for-each-card`; mutants in `eng_discard`) (a row works from the graveyard only, not from exile) | `index` | partial 702.29c-702.29d: no lowering in `gx-front` or `gx-compile` emits `On::Discard` for real card text, and no follow-up brief is queued; gx follows (3 scn) |
| 702.29e | Cycling: typecycling searches for a card of the type, reveals it, puts it in the hand and shuffles | `gx-front::lower::cycling` lowers a real typecycling ability (origin `Cycling` with a search) to a hand-scoped ability whose body is the search chain; scenario `a-real-basic-landcycling-card-searches-for-a-basic-land`, mutant `TypecyclingDraws` (`cr_compile_kw2b`) | `compile` | follows; gx follows (a-real-basic-landcycling-card-searches-for-a-basic-land) |
| 702.29f | Cycling: typecycling abilities are cycling abilities | `gx-compile::keyword` typecycling keeps the cycling bit | `compile` | partial 702.29f: Activated.Cycling matchers skip typecycling...; gx unproven |
| 702.34-702.34a | Flashback: cast from the graveyard for the flashback cost; exiled when it would leave the stack | `gx-core::control::cast::origin`: `list` walks the seat's graveyard and offers the cast with cast-as mode 8, `leave_to` / `leave_to_slot` names exile for the stack object that carries it (resolved or fizzled via `gx-core::control::resolve`, countered via `gx-core::exec`, or moved by an effect: `gx-core::exec::zone_move` for `MOVE`, with the set move and put-onto-battlefield paths; any exit), `base` is the permission's cost | `frame` | follows 1 of 2; partial 702.34a: a flashback cost with a part that is not mana is refused by shape; gx follows (5 scn) |
| 702.35-702.35c | Madness: discard into exile, trigger, cast for the madness cost; put into the graveyard otherwise | `gx-front::lower::mech::kw3::unearth` lowers real cards to `Keyword::Madness`; `gx-compile::cycling::madness` makes a `ZoneMove` replacement definition (discard only, the card itself in any zone, routine `MADNESS`) and the cost `Program::madness_cost` serves; `gx-core::replace` exiles the discarded card and `replace::rider` marks it (`marks::link::MADNESS`); `gx-core::trigger::madness` pends the owner's trigger, whose built-in routine casts it (`CAST` with `MAY` and `MADNESS`, cast-as mode `origin::MADNESS`, `origin::madness` pays the madness cost with no timing test) or puts it into the graveyard; scenarios `a-real-madness-card-is-cast-for-its-madness-cost` (mutants `MadnessNotReplaced`, `MadnessNotMarked`, `MadnessPaysManaCost`) and `a-real-madness-card-not-cast-goes-to-the-graveyard` (`MadnessNotReplaced`, `MadnessNotMarked`, `MadnessDeclineStays`); a madness spell leaves the stack as any spell does (`origin::leave_to_slot` names no zone for it), scenario `a-real-madness-spell-resolves-into-the-graveyard` (`MadnessSpellExiled`) | `index` | follows 1 of 4; partial 702.35a: mandatory exile; granted madness ignored (printed...; unknown 702.35c: (helper); gx follows on real cards (3 scn); granted madness unlowered |
| 702.49-702.49d | Ninjutsu: return an unblocked attacker you control; enters tapped and attacking the same target | `gx-core::control::activate` hand-zone activated ability, `DeclareAttacker` (put flag) (508.4) | `op` | follows; gx unbuilt |
| 702.52-702.52b | Dredge: instead of drawing, mill N and return this card; only with N cards in library | `gx-view::repl_index` draw replacement | `index` | follows; gx unbuilt |
| 702.53-702.53b | Transmute: pay, discard, search for a card with equal mana value; sorcery speed | `gx-core::control::activate` hand-zone activated ability | `op` | follows; gx unbuilt |
| 702.57-702.57b | Forecast: reveal from hand during your upkeep, once each turn | `gx-core::control::activate` hand-zone ability with an upkeep and once-per-turn check | `check` | not-impl: SILENT: upkeep/once/hand gate unmodelled; gx unbuilt |
| 702.59-702.59a | Recover: when a creature goes to your graveyard, pay to return this card or exile it | `gx-core::trigger` graveyard-zone entry in `trig_index` | `index` | follows; gx unbuilt |
| 702.62-702.62b | Suspend: three abilities; what "suspended" means | `gx-front::lower::mech::kw3::kw4::suspend` lowers real cards to `Keyword::Suspend`; `gx-compile::mech::suspend` records N and the cost (`Program::suspend`); `gx-core::control::special::suspend` lists and takes the special action (a cost-only frame: `EXILE`, then `ADD_COUNTERS` time); `gx-core::trigger::suspend` pends the upkeep tick for each suspended card and the last-counter cast (`CAST` free and may); `gx-core::control::cast::suspend` casts it with cast-as mode `SUSPEND`, whose creature spell enters with the suspend mark (`gx-view::ce::riot` haste), cleared by a control change (`control::follow`); scenarios `a-real-suspend-card-is-exiled-with-its-time-counters` (mutants `SuspendNoCounters`, `SuspendOneCounter`), `a-real-suspend-card-waits-for-its-owners-main-phase` (`SuspendAnyTime`), `a-real-suspended-creature-is-cast-with-haste` (`SuspendUpkeepIgnored`, `SuspendLastCounterIgnored`, `SuspendHasteIgnored`), `a-real-suspended-card-not-cast-stays-in-exile` (`SuspendTicksWithoutCounters`), `a-suspended-creature-loses-haste-when-another-player-takes-it` (`SuspendHasteKept`: `cast::suspend::haste_lost`, four seats) | `compile` | deviates: the action, the upkeep tick and the final-counter cast are turn...; gx follows: real suspend cards are exiled with their time counters, tick down at their owner's upkeep and are cast free, a creature with haste |
| 702.62c | Suspend: prohibitions on casting checked as you suspend | `gx-core::control::cast::suspend::could_begin`: the card's timing, split second and the legend rule for a legendary instant or sorcery | `check` | deviates: the action, the upkeep tick and the final-counter cast are turn...; gx unproven: split second is read; no scenario yet |
| 702.62d | Suspend: casting it follows alternative cost rules | `gx-core::trigger::suspend` `CAST` with `FREE`, `gx-core::control::cast::suspend::begin_resolving` (601.2b, 601.2f-h); scenario `a-real-suspended-creature-is-cast-with-haste`, mutant `SuspendCastPaysManaCost` | `frame` | deviates: the action, the upkeep tick and the final-counter cast are turn...; gx follows: the cast pays no mana cost |
| 702.65-702.65b | Aura Swap: exchange this Aura with an Aura card in your hand | `gx-core::control::activate` activated ability; an exchange routine: two `ZoneMove` events in one event batch | `op` | not-impl: LOUD (1); gx unbuilt |
| 702.67-702.67b | Fortify: attach to a land you control, sorcery speed | `gx-core::control::activate` activated ability; `Attach` op | `op` | follows; gx follows (1 scn) |
| 702.67c | Fortify: multiple fortify abilities on one Fortification may each be used | `gx-core::control::activate` one ability row per fortify ability; scenario word `fortify MANA` (`a-fortification-with-two-fortify-abilities-activates-each-on-its-own`, mutant `FortifyFirstOnly`) | `op` | follows; gx partial: scenario words only; no real face with two fortify abilities lowers |
| 702.71-702.71a | Transfigure: sacrifice this, search for a creature card with equal mana value | `gx-core::control::activate` activated ability | `op` | not-impl: LOUD (1); gx unbuilt |
| 702.77-702.77b | Reinforce: discard this card to put counters on target creature, instant speed | `gx-core::control::activate` hand-zone activated ability; scenario `reinforce-discards-the-card-for-counters-on-a-creature`, mutant `ReinforceOneExtraCounter` | `op` | follows; gx unproven |
| 702.81-702.81a | Retrace: cast from the graveyard by discarding a land card as an additional cost | `gx-view::cast_cand` graveyard permission with an additional cost | `check` | follows; gx unbuilt |
| 702.84-702.84a | Unearth: return from the graveyard with haste; exiled at the next end step or instead of leaving | `gx-front::lower::mech::kw3::unearth` lowers real cards to `Keyword::Unearth`; `gx-compile::cycling::unearth` makes the sorcery-speed graveyard ability (`PUT_ONTO_BATTLEFIELD`, a haste grant, `UNEARTH`); `gx-core::control::activate::hand` lists it from its owner's graveyard; `gx-core::exec::unearth`, `replace::unearth` (delayed end-step exile trigger and leave-battlefield exile redirect); scenarios `a-real-unearth-card-returns-from-the-graveyard-for-one-turn` (mutants `UnearthNotMarked`, `UnearthAnyTime`, `UnearthNoHaste`) and `an-unearthed-creature-is-exiled` (`UnearthOpIgnored`) | `op` | follows; gx follows: real unearth cards return from the graveyard with haste at sorcery speed and are exiled at the end step or instead of leaving |
| 702.87-702.87c | Level Up: add a level counter at sorcery speed; level-symbol abilities | `gx-core::control::activate` activated ability; level bands as `ce` statics with a counter condition | `view` | follows; gx unbuilt |
| 702.88-702.88b | Rebound: cast from hand: exile on resolution, cast free at your next upkeep | `gx-front::lower::mech::kw3::unearth` lowers real cards to `Keyword::Rebound`; `gx-compile::mech` keeps it on an instant or sorcery face (`Mech::rebound`, served by `Program::rebound`); `gx-core::control::cast::origin::rebound` designates the cast-from fact (`facts::id::CAST_FROM`) as a rebound face cast from a hand commits and, as the spell resolves (not when it is removed, 608.2b), sends it to exile instead of the graveyard and writes the delayed record `trigger::rebound::record` (`StepBegin` upkeep, `YOUR_SEAT`, once, naming the exiled card); its built-in routine `REBOUND` casts the card from exile (`CAST` with `MAY` and `FREE`, no timing test, 608.2g) or leaves it there; scenarios `a-real-rebound-spell-is-exiled-and-cast-again-at-the-next-upkeep` (mutants `ReboundNotCompiled`, `ReboundIgnoresCastZone`, `ReboundAnyUpkeep`, `ReboundCastPaysManaCost`) and `a-real-rebound-spell-not-cast-stays-in-exile` (`ReboundNotCompiled`, `ReboundAnyUpkeep`, `ReboundNotOnce`) | `index` | follows; gx follows on real cards (2 scn) |
| 702.88c | Rebound: multiple instances on one spell are redundant | `Mech::rebound` is one flag per face, so a second instance adds nothing | `compile` | follows; gx unproven |
| 702.94-702.94b | Miracle: reveal as the first card drawn this turn; cast for its miracle cost from the trigger | `gx-core::trigger` draw entry with a first-draw `HISTORY` condition | `index` | follows; gx unbuilt |
| 702.97-702.97a | Scavenge: exile from the graveyard to put +1/+1 counters equal to its power on target creature | `gx-core::control::activate` graveyard ability, sorcery timing | `op` | follows; gx unbuilt |

</details>

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/702-keyword-abilities.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/702-keyword-abilities.md) | mostly correct; suspend deviates; forecast absent | Coverage: suspend's pieces are turn actions rather than triggers (702.62 deviates), forecast is unmodelled (702.57), aura swap and transfigure are unregistered, madness ignores granted madness (702.35a partial). |
| Forge | `Keyword` entries in the table | not established | Not read for this doc. |
| XMage | ability classes in the table | not established | Forecast and transfigure have no XMage class at the pin (see the table); not read further. |
| phase.rs | `Keyword` enum | not established | Not read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Flashback spell countered: exiled, not put into the graveyard | 702.34a |
| Madness card discarded: exiled, trigger, cast for the madness cost; if not cast, it goes to the graveyard | 702.35a |
| Ninjutsu: the new creature attacks the planeswalker the returned creature attacked and is unblocked | 702.49a, 508.4 |
| Dredge with fewer cards in the library than N: not offered | 702.52b |
| Suspend: last time counter removed, cast without paying; a creature gains haste | 702.62a |
| Unearthed creature would be bounced: exiled instead | 702.84a |
| Rebound spell cast from a hand: exiled as it resolves, cast free at its controller's next upkeep, else it stays in exile | 702.88a, 702.88b |
| Miracle: second card drawn this turn cannot be revealed | 702.94a |
| Equip at instant speed is not offered | 702.6a |

</details>
