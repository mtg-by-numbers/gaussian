# CR 702 (triggers group) Triggered Keyword Templates

Twenty-one keywords are a triggered ability and nothing else, or a triggered
ability plus an event other cards watch ("whenever a creature evolves").
Each compiles to a **keyword template** with a `trig_index` entry: an event
kind, a subject filter, an optional intervening if, and a routine. Nothing
in exec knows the keyword's name. Design:
[triggered abilities](../hld/08-triggers.md),
[IR, program and filters](../hld/02-ir-program-filters.md); combat events
from [combat](../hld/10-combat.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to events other cards watch: Evolved, Exploited, Mentored, Trained, Firebent: 11 boxes, coloured steps, decisions and stores.](img/702-b-triggers-1.svg)

The template is built once per keyword; the card supplies only parameters
(N, a cost). A granted keyword (layer 6) adds `(template id, parameter
index)`, so prowess granted by an effect costs exactly what printed prowess
costs.

| Facet | Read | Written |
|---|---|---|
| `CHARS_PT`, `CHARS_TYPES` (evolve, mentor, training, increment) | yes, through the subject and intervening-if filters | no |
| `LIFE` (dethrone), combat record (melee, myriad) | yes | no |
| `COUNTERS`, `DESIGNATION` (renowned) | intervening if | the routines |
| `POOL` rider (firebending) | no | `AddMana` with an until-end-of-combat rider |

Cost per transition: one `trig_index` probe per event of the template's
kind, as for any trigger; an intervening if costs one filter run at trigger
time and one at resolution. No allocation: pending triggers use the store's
fixed pending area.

## Keywords

<!-- main-table -->
| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Evolve (702.100) | trigger on `ZoneMove` to the battlefield, subject another creature you control; intervening if: its power or toughness exceeds this creature's (checked again at resolution); effect: one +1/+1 counter; event `Act` (evolved) | [08 triggers](../hld/08-triggers.md) | [`EVOLVE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L77) | [`EvolveAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EvolveAbility.java) |
| Extort (702.101) | trigger on `Cast` by you; effect: optional pay {W/B}, each opponent loses 1, you gain the total lost | [08 triggers](../hld/08-triggers.md) | [`EXTORT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L80) | [`ExtortAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ExtortAbility.java) |
| Dethrone (702.105) | trigger on `DeclareAttacker` for self, defender = player with the most life or tied; effect: one +1/+1 counter | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md) | [`DETHRONE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L54) | [`DethroneAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DethroneAbility.java) |
| Prowess (702.108) | trigger on `Cast` of a noncreature spell by you; effect: +1/+1 until end of turn (a layer 7c `ce` entry) | [08 triggers](../hld/08-triggers.md), [06 layers](../hld/06-layers.md) | [`PROWESS`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L151) | [`ProwessAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ProwessAbility.java) |
| Exploit (702.110) | trigger on self entering; effect: optional sacrifice of a creature; event `Act` (exploited) | [08 triggers](../hld/08-triggers.md) | [`EXPLOIT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L79) | [`ExploitAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ExploitAbility.java) |
| Renown (702.112) | trigger on combat damage to a player by self; intervening if: not renowned; effect: N counters, `Designate` renowned | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md) | [`RENOWN`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L162) | [`RenownAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RenownAbility.java) |
| Ingest (702.115) | trigger on combat damage to a player by self; effect: that player exiles the top card of their library | [08 triggers](../hld/08-triggers.md) | [`INGEST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L111) | [`IngestAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/IngestAbility.java) |
| Myriad (702.116) | trigger on self attacking; effect: per opponent other than the defending player, optional token copy tapped and attacking that player or a planeswalker they control; delayed trigger exiles the tokens at end of combat | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md), [11 copies and faces](../hld/11-copy-faces.md), [13 multiplayer](../hld/13-multiplayer.md) | [`MYRIAD`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L134) | [`MyriadAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MyriadAbility.java) |
| Melee (702.121) | trigger on self attacking; effect: +1/+1 per opponent attacked this combat (read from the combat record) | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md), [13 multiplayer](../hld/13-multiplayer.md) | [`MELEE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L123) | [`MeleeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MeleeAbility.java) |
| Fabricate (702.123) | trigger on self entering; effect: choose N +1/+1 counters or N 1/1 Servo tokens | [08 triggers](../hld/08-triggers.md) | [`FABRICATE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L81) | [`FabricateAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FabricateAbility.java) |
| Afflict (702.130) | trigger on self becoming blocked; effect: defending player loses N | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md) | [`AFFLICT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L13) | [`AfflictAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AfflictAbility.java) |
| Mentor (702.134) | trigger on self attacking; target an attacking creature with less power; effect: one +1/+1 counter; event `Act` (mentored) | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md) | [`MENTOR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L124) | [`MentorAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MentorAbility.java) |
| Afterlife (702.135) | trigger on self dying (`ZoneMove` battlefield to graveyard, LKI); effect: N 1/1 white and black flying Spirits | [08 triggers](../hld/08-triggers.md) | [`AFTERLIFE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L14) | [`AfterlifeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AfterlifeAbility.java) |
| Demonstrate (702.144) | trigger on casting self; effect: optional copy with new targets, then a chosen opponent copies it too | [08 triggers](../hld/08-triggers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`DEMONSTRATE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L53) | [`DemonstrateAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DemonstrateAbility.java) |
| Training (702.149) | trigger on self attacking with another attacker of greater power; effect: one +1/+1 counter; event `Act` (trained) | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md) | [`TRAINING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L194) | [`TrainingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/TrainingAbility.java) |
| For Mirrodin! (702.163) | trigger on self entering; effect: create a 2/2 red Rebel and attach this Equipment to it | [08 triggers](../hld/08-triggers.md) | [`FOR_MIRRODIN`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L90) | [`ForMirrodinAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ForMirrodinAbility.java) |
| Backup (702.165) | trigger on self entering; target a creature; effect: N +1/+1 counters, and if another creature, one until-end-of-turn continuous record of `GrantKeyword` and `GrantTrigger` changes for the abilities printed below it (a triggered ability is granted as an appended copy of the printed one, fixed at compile; an activated or static one below refuses) | [08 triggers](../hld/08-triggers.md), [06 layers](../hld/06-layers.md) | [`BACKUP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L22) | [`BackupAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BackupAbility.java) |
| Mobilize (702.181) | trigger on self attacking; effect: N 1/1 red Warriors tapped and attacking; delayed sacrifice at the next end step | [08 triggers](../hld/08-triggers.md), [10 combat](../hld/10-combat.md) | [`MOBILIZE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L128) | [`MobilizeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MobilizeAbility.java) |
| Job Select (702.182) | trigger on self entering; effect: create a 1/1 colourless Hero and attach this Equipment to it | [08 triggers](../hld/08-triggers.md) | [`JOB_SELECT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L114) | [`JobSelectAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/JobSelectAbility.java) |
| Firebending (702.189) | trigger on self attacking; effect: add N {R} that does not empty until end of combat; event `Act` (firebent) | [08 triggers](../hld/08-triggers.md) | [`FIREBENDING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L84) | [`FirebendingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FirebendingAbility.java) |
| Increment (702.191) | trigger on `Cast` by you; intervening if: this is a creature and mana spent exceeds its power or toughness; effect: one +1/+1 counter | [08 triggers](../hld/08-triggers.md) | [`INCREMENT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L108) | [`IncrementAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/IncrementAbility.java) |

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

<details>
<summary>Rule map, every rule id to its home: 65 rows</summary>

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.100 | Evolve: group title | `gx-compile::keyword` trigger template | `compile` | none; gx n/a: group title |
| 702.100a | Evolve: entering creature with greater power or toughness; one counter | `gx-view::trig_index` entry on `ZoneMove`; the event-time size test reads the source through `gx-core::trigger::operand` (`gx-compile::filter::fills::TRIGGER`); the resolution re-test is a routine `If` over the entering creature as it last existed; lowered by `gx-front::lower::mech::kw3::kw4`: scenario `a-real-evolve-creature-grows-on-greater-power-or-toughness`, mutants `EvolvePowerOnly`, `EvolveNoResolutionTest` (`cr_compile_kw2a`), `TriggerOperandUnread` (`eng_keyword`) | `index` | partial: evolve intervening-if trigger and resolution recheck incomplete; gx follows (1 scn) |
| 702.100b | Evolve: "evolves" means a counter was put by its own evolve | `gx-state::event` `Act` (evolved) from the routine | `event` | follows; gx unbuilt |
| 702.100c | Evolve: a noncreature has no greater power or toughness | intervening if filter: both sides must be creatures; the resolution re-test checks the evolver is still a creature; at the event a noncreature source has no size to compare (`gx-core::trigger::operand`): scenario `a-noncreature-cannot-evolve-or-trigger-evolve`, mutant `TriggerOperandUnread` (`eng_keyword`) | `filter` | follows; gx partial: event-time check proven with hand-written def scenario; the resolution re-test also requires the evolver to still be a creature (`gx-front::lower::mech::kw3::kw4`, unit test); no scenario yet, since no lowered card makes a creature a noncreature at instant speed (RS-702-100c) |
| 702.100d | Evolve: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.101 | Extort: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.101a | Extort: on each spell you cast, pay {W/B} to drain each opponent 1 | `gx-front::lower::mech::kw3::trig`: one optional hybrid payment, offered only when it can be paid, its half chosen as it is paid (118.12, 118.13b; scenario `extort-asks-which-half-is-paid-once-it-is-accepted`) | `index` | follows; gx follows |
| 702.101b | Extort: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.105 | Dethrone: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.105a | Dethrone: attacks the player with the most life or tied | `gx-compile::mech::dethrone` pushes an `Attacks(this)` trigger row whose intervening condition is `cond::DEFENDER_MOST_LIFE` (`gx-core::trigger::cond::compare`, CR 508.1b: attacking a planeswalker is not attacking a player): scenarios `dethrone-grows-an-attacker-of-the-player-with-the-most-life`, `dethrone-counts-a-tie-for-the-most-life` and `dethrone-attacking-a-planeswalker-adds-no-counter`, mutants `DethroneNotCompiled` (`cr_compile_d`), `DethroneNeedsStrictlyMost` and `MostLifeReadsDefendingPlayer` (`m1p_history`) | `index` | follows; gx follows (3 scn) |
| 702.105b | Dethrone: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.108 | Prowess: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.108a | Prowess: noncreature spell cast; +1/+1 until end of turn | `gx-view::trig_index` entry on `Cast`; scenario `prowess-pumps-only-on-a-noncreature-spell`, mutant `ProwessHearsCreatureSpells` | `index` | follows; gx follows (1 scn) |
| 702.108b | Prowess: instances trigger separately | keyword `independent`: one trigger per instance; scenario `a-real-two-prowess-instances-each-pump-the-creature` | `compile` | follows; gx follows (1 scn) |
| 702.110 | Exploit: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.110a | Exploit: optional sacrifice on entry | `gx-view::trig_index` entry on self entering | `index` | follows; gx unbuilt |
| 702.110b | Exploit: "exploits a creature" | `gx-state::event` `Act` (exploited) from the routine | `event` | follows; gx unbuilt |
| 702.112 | Renown: group title | `gx-compile::keyword` trigger template: scenario `a-creature-with-renown-gets-counters-and-becomes-renowned` (hand-written trigger: `triggered combat-damage this`, `intervening renowned eq 0`, `ADD_COUNTERS` then `DESIGNATE #OBJ_RENOWNED`), mutant `RenownedNotDesignated` (`eng_renown`) | `compile` | follows; `gx-front::lower::mech::renown` lowers the release's `Renown` node (`Cond::Renowned`, `Effect::BecomeRenowned`); real-card scenario `a-real-renown-creature-is-renowned-after-its-first-hit-only`; gx follows |
| 702.112a | Renown: combat damage to a player, if not renowned, N counters and renowned | `gx-view::trig_index` entry on `DamageDealt` (combat, player); the event-time test is `cond::RENOWNED` (`gx-core::trigger::cond`): scenarios `a-creature-with-renown-gets-counters-and-becomes-renowned`, `a-double-striker-with-renown-is-renowned-after-the-first-hit`, mutant `RenownCondIgnored` (`eng_renown`) | `index` | follows; the real-card scenario `a-real-renown-creature-is-renowned-after-its-first-hit-only` reads the lowered trigger; gx follows |
| 702.112b | Renown: the renowned designation | `DESIGNATE`/`UNDESIGNATE` `OBJ_RENOWNED` sets the facts bit `RENOWNED` of a live battlefield permanent (`gx-core::exec::status::flag_designation`); cleared by a zone change (new object): scenarios `renowned-lasts-only-while-the-permanent-stays`, `a-creature-with-renown-gets-counters-and-becomes-renowned`, mutant `RenownedNotDesignated` (`eng_renown`) | `event` | follows; the real-card scenario `a-real-renown-creature-is-renowned-after-its-first-hit-only` reads the lowered designation; gx follows |
| 702.112c | Renown: instances trigger separately; only the first does anything | keyword `independent`: one trigger per instance; intervening if rechecked at resolution by `GET #RENOWNED` (`gx-core::facts::renowned`): scenario `two-renown-instances-put-counters-once`, mutant `RenownRecheckUnseen` (`eng_renown`) | `compile` | follows; real cards lower the same trigger once per instance; gx follows |
| 702.115 | Ingest: group title | `gx-compile::keyword` trigger template: scenario `an-ingest-creature-exiles-the-top-card-of-the-library`, mutant `DamageTriggersNeverListed` (`rules_scn_702_trig_b`) | `compile` | partial: no `gx-front` lowering emits it, hand-written def scenarios only; gx follows |
| 702.115a | Ingest: combat damage to a player exiles their top card | `gx-view::trig_index` entry on `DamageDealt` (combat, player): scenario `an-ingest-creature-exiles-the-top-card-of-the-library`, mutant `DamageTriggersNeverListed` (`rules_scn_702_trig_b`) | `index` | partial: no `gx-front` lowering emits it, hand-written def scenarios only; gx follows |
| 702.115b | Ingest: instances trigger separately | keyword `independent`: one trigger per instance: scenario `two-ingest-instances-each-trigger-separately`, mutant `OnlyFirstInstanceTriggers` (`rules_scn_702_trig_b`) | `compile` | partial: no `gx-front` lowering emits it, hand-written def scenarios only; gx follows |
| 702.116 | Myriad: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.116a | Myriad: token copies attacking each other opponent; exiled at end of combat | `gx-view::trig_index` entry on `DeclareAttacker`; `gx-core::control::combat` add attacker; delayed trigger | `index` | follows; gx unbuilt |
| 702.116b | Myriad: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.121 | Melee: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.121a | Melee: +1/+1 per opponent you attacked this combat | `gx-view::trig_index` entry on `DeclareAttacker`; count from the combat record | `index` | follows; gx unbuilt |
| 702.121b | Melee: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.123 | Fabricate: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.123a | Fabricate: N counters or N Servos on entry | `gx-view::trig_index` entry on self entering; `gx-core::control::choose`; lowered by `gx-front::lower::mech::kw3` (the choice while the permanent is on the battlefield, the Servos alone once it is gone): scenario `a-real-fabricate-creature-takes-counters-or-servos`, mutants `FabricateAlwaysCounters`, `FabricateChoiceWhenGone` (`cr_compile_kw2a`) | `index` | follows; gx follows (1 scn) |
| 702.123b | Fabricate: instances trigger separately | keyword `independent`: one trigger per instance: scenario `two-fabricate-instances-each-trigger-separately`, mutant `OnlyFirstInstanceTriggers` (`rules_scn_702_trig_b`) | `compile` | partial: no `gx-front` lowering emits it, hand-written def scenarios only; gx follows |
| 702.130 | Afflict: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.130a | Afflict: becomes blocked, defending player loses N | `gx-view::trig_index` entry on `DeclareBlocker` | `index` | follows; gx unbuilt |
| 702.130b | Afflict: instances trigger separately | keyword `independent`: one trigger per instance: scenario `two-afflict-instances-each-trigger-separately`, mutant `OnlyFirstInstanceTriggers` (`rules_scn_702_trig_b`) | `compile` | follows; gx partial: proven on a stand-in with two becomes-blocked triggers (1 scn); the keyword is not lowered |
| 702.134 | Mentor: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.134a | Mentor: counter on target attacker with less power | `gx-view::trig_index` entry on `DeclareAttacker`; target filter on `CHARS_PT`; lowered by `gx-front::lower::mech::kw3`: scenario `a-real-mentor-creature-grows-a-lesser-attacker`, mutant `MentorAnyPower` (`cr_compile_kw2a`) | `index` | follows; gx follows (1 scn) |
| 702.134b | Mentor: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.134c | Mentor: "mentors" triggers on that ability resolving with that target | `gx-state::event` `Act` (mentored) (source, target) | `event` | follows; gx unbuilt |
| 702.135 | Afterlife: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.135a | Afterlife: dies, N flying Spirit tokens | `gx-view::trig_index` entry on `ZoneMove` battlefield to graveyard, LKI; the flying Spirit tokens lowered by `gx-front::lower::mech`: scenario `a-dying-afterlife-creature-leaves-flying-spirits`, mutant `AfterlifeTokenNoFlying` (`cr_compile_kw2b`) | `index` | follows; gx follows (1 scn) |
| 702.135b | Afterlife: instances trigger separately | keyword `independent`: one trigger per instance: scenario `two-afterlife-instances-each-trigger-separately`, mutant `OnlyFirstInstanceTriggers` (`rules_scn_702_trig_b`) | `compile` | partial: no `gx-front` lowering emits it, hand-written def scenarios only; gx follows |
| 702.144 | Demonstrate: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.144a | Demonstrate: on cast, optionally copy, then an opponent copies | `gx-view::trig_index` entry on `Cast` of self; `COPY_STACK_OBJECT` op ([11](../hld/11-copy-faces.md)) | `index` | follows; gx unbuilt |
| 702.149 | Training: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.149a | Training: attacks with a greater-power attacker; one counter | `gx-view::trig_index` entry on `DeclareAttacker` with an attacker-set filter | `index` | follows; gx unbuilt |
| 702.149b | Training: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | follows; gx unbuilt |
| 702.149c | Training: "trains" means its training put counters | `gx-state::event` `Act` (trained) | `event` | follows; gx unbuilt |
| 702.163 | For Mirrodin!: group title | `gx-front::lower::mech::kw3` trigger expansion | `compile` | follows; gx follows (1 scn) |
| 702.163a | For Mirrodin!: 2/2 Rebel token, attach this Equipment | `gx-view::trig_index` entry on self entering; `CREATE_TOKEN`, `ATTACH_TO`; lowered by `gx-front::lower::mech::kw3`: scenario `a-real-for-mirrodin-equipment-makes-a-rebel-and-attaches`, mutant `ForMirrodinAttachDropped` (`cr_compile_kw2a`) | `index` | follows; gx follows (1 scn) |
| 702.165 | Backup: group title | `gx-front` lowers `Ability::Backup` to a self-enter trigger; `gx-compile` compiles it as any triggered ability | `compile` | follows; gx partial: activated and static abilities below refuse (`engine:backup grants activated`, `engine:backup grants static`) pending GT3b; keyword and triggered grants play |
| 702.165a | Backup: N counters on target; another creature gains the printed non-backup abilities | enter trigger: `AddCounters`, then `If(Is(Target(0), Not(SameObject(Source))))` over one `Continuous` of `GrantKeyword` and `GrantTrigger` until end of turn; a granted trigger is an extra trigger row after the card's own, named by `Op::GrantTrigger`; scenario `a-real-backup-creature-grows-and-arms-another-creature`, toggle `BackupGrantDropped` (`cr_compile_kw2a`) | `index` | follows; gx follows on real cards (1 scn) for keyword and triggered grants; activated and static grants refuse by name (`engine:backup grants activated`, `engine:backup grants static`) pending GT3b |
| 702.165b-702.165c | Backup: printed order kept in copies; only printed abilities are granted | the change list is the printed abilities below the keyword, in order, lowered from the card definition, not `chars`; each granted triggered ability is its own appended copy of the printed one | `compile` | follows; gx partial: keyword and triggered grants; activated refused pending GT3b |
| 702.165d | Backup: the granted set is fixed as the trigger is put on the stack | the granted rows and the change list are fixed at compile and the record is made by the trigger's routine, so the backup creature losing its abilities or leaving changes nothing; nothing is stored on the stack object; scenario `a-real-backup-grant-stays-when-the-backup-creature-leaves`, toggle `BackupGrantNeedsSource` (`cr_compile_kw2a`) | `frame` | follows; gx follows on real cards (1 scn) for keyword and triggered grants |
| 702.181 | Mobilize: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.181a | Mobilize: N Warriors tapped and attacking, sacrificed at the next end step | `gx-view::trig_index` entry on `DeclareAttacker`; delayed trigger | `index` | follows; gx unbuilt |
| 702.182 | Job select: group title | `gx-front::lower::mech::kw3` trigger expansion | `compile` | follows; gx follows (1 scn) |
| 702.182a | Job select: 1/1 Hero token, attach this Equipment | `gx-view::trig_index` entry on self entering; `CREATE_TOKEN`, `ATTACH_TO`; lowered by `gx-front::lower::mech::kw3`: scenario `a-real-job-select-equipment-makes-a-hero-and-attaches`, mutant `JobSelectAttachDropped` (`cr_compile_kw2a`) | `index` | follows; gx follows (1 scn) |
| 702.189 | Firebending: group title | `gx-compile::keyword` trigger template | `compile` | follows; gx unbuilt |
| 702.189a | Firebending: add N {R} that stays until end of combat | `gx-view::trig_index` entry on `DeclareAttacker`; `gx-core::mana` pool rider until end of combat | `index` | follows; gx unbuilt |
| 702.189b | Firebending: "firebends" triggers on its resolution | `gx-state::event` `Act` (firebent) | `event` | follows; gx unbuilt |
| 702.191 | Increment: group title | `gx-compile::keyword` trigger template | `compile` | partial: No is-a-creature check; gx unbuilt |
| 702.191a | Increment: mana spent exceeds this creature's power or toughness; one counter | `gx-view::trig_index` entry on `Cast`; the trigger row's `MANA_SPENT` test reads the cast's mana spent against the source's power or toughness (`gx-core::trigger::cond::arms`), tested again on resolution; the counter is guarded by an is-a-creature test; lowered by `gx-front::lower::mech::kw3::trig`: scenario `a-real-increment-creature-grows-when-mana-spent-beats-power-or-toughness`, mutants `IncrementToughnessOnly`, `IncrementIfDropped` (`cr_keywords_1`) | `index` | partial: No is-a-creature check; gx follows (1 scn) |
| 702.191b | Increment: instances trigger separately | keyword `independent`: one trigger per instance | `compile` | partial: No is-a-creature check; gx unbuilt |

</details>

## How the reference engines do it

![Triggers group: keywords (of 21) each engine names: gorge all ids follow 19, Forge Keyword 21, XMage class 21, phase.rs Keyword 20.](img/702-b-triggers-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`kwEvolve`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/cards/kw_evolve.go), [`incrementAdmits`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/trigmatch/cast.go) | follows 56 of 66 ids, partial 9 | Evolve's trigger row is partial (702.100a); increment lacks the is-a-creature check (702.191). |
| Forge | [evolve and increment conditions](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/trigger/Trigger.java#L377), [evolve trigger string](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/CardFactoryUtil.java#L987) | evolve correct at trigger time; resolution recheck not established | The keyword becomes a parsed trigger string (changes zone, creature you control, other); the power and toughness comparison and the both-creatures rule (702.100c) sit in one hard-coded keyword branch of the trigger requirement test. |
| XMage | [`EvolveAbility.checkInterveningIfClause`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EvolveAbility.java#L77) | evolve correct | An enters-the-battlefield-all triggered ability with an intervening-if override comparing the source (or its LKI) with the entering creature, which XMage tests both when it triggers and when it resolves. |
| phase.rs | [trigger matcher registry](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/trigger_matchers.rs#L639) | evolve not established | Evolve is a trigger mode mapped to the shared zone-change matcher in a registry built by `insert` calls; the comparison is delegated to a trigger-condition check that was not read. |

What gaussian takes: XMage's "keyword = ordinary triggered ability with an
intervening if", which our template is; what it avoids: Forge's per-keyword
branches inside the generic trigger test, which make every trigger pay for
evolve's comparison.

## Scenarios

<details>
<summary>Full numbers: scenarios, 9 rows</summary>

| Scenario | Proves |
|---|---|
| Evolve: a 2/2 enters, the evolver is pumped to 3/3 in response; no counter | 702.100a |
| Evolve with an entering noncreature artifact: no trigger | 702.100c |
| Two prowess instances: two triggers, +2/+2 | 702.108b |
| Renown twice in one combat (double strike): one set of counters | 702.112c |
| Myriad in a four-player game: tokens attack each other opponent and are exiled at end of combat | 702.116a |
| Melee after attacking two opponents: +2/+2 | 702.121a |
| Backup on another creature after the backup creature lost its abilities in response: the grant is unchanged | 702.165d |
| Firebending mana survives the declare blockers step and is gone after combat | 702.189a |
| Increment on a noncreature permanent (e.g. an unanimated Vehicle): no trigger | 702.191a |

</details>
