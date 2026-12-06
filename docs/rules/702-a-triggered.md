# CR 702 (triggered group) Triggered Keyword Templates

Twenty-eight keywords are mostly triggered abilities. Each compiles to one or
more `trig_index` entries over an existing event kind (`StepBegin`,
`DeclareAttacker`, `DeclareBlocker`, `CastCommitted`, `ZoneMove`, `DamageDealt`),
sometimes with an enters replacement for counters or a linked-ability record. One
entry is made per instance of the keyword, so several instances trigger
separately. Design: [triggered abilities](../hld/08-triggers.md),
[combat](../hld/10-combat.md), [IR, program and filters](../hld/02-ir-program-filters.md).
Terms: [glossary](../glossary.md).

## Mechanism

```mermaid
flowchart LR
  IR["keyword N in IR<br/>(one per instance)"] --> CO["gx-compile::keyword"]
  CO --> TE["trig_index entry:<br/>event kind + subject filter + condition"]
  CO -. some .-> ER["enters replacement:<br/>counters (fading, modular, graft, vanishing)"]
  CO -. some .-> LK["linked-ability record:<br/>haunt, champion, hideaway, soulbond"]
  EV["events: StepBegin, DeclareAttackers,<br/>DeclareBlockers, Cast, ZoneMove, DamageDealt"] --> TE
  TE --> TO["TriggerOrder frame, then the stack"]
  TO --> RS["Resolve: the keyword's routine,<br/>N read from its operand"]
```

| Facet | Read | Written |
|---|---|---|
| event payloads (combat event batch, cast, zone move with LKI) | yes | no |
| `COUNTERS` (persist, undying, modular) | yes, from LKI | by the routines |
| `HISTORY` (storm, gravestorm, echo) | yes | by cast and zone events |

Cost per transition: one `trig_index` probe per event kind emitted; entries
for these keywords sit under the event kinds above and cost nothing on other
events. No allocation.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md): sig bit, abilities, statics, replacements, checks, cast options, instances (`independent` or `redundant`, CR 113.2c) and events. A check named here as `AttackForbid`, `BlockForbid` or `TargetForbid` is the kind of the contract's named check (for flying, `BLOCK_EVASION_FLYING` is a `BlockForbid`).

<!-- main-table -->
| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Rampage (702.23) | `DeclareBlocker`; the count read at resolution (one trigger per instance) | [`RAMPAGE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L153) | [`RampageAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RampageAbility.java) |
| Cumulative Upkeep (702.24) | step begin (upkeep) (one trigger per instance; payment is a `Choose`) | [`CUMULATIVE_UPKEEP`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L45) | [`CumulativeUpkeepAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CumulativeUpkeepAbility.java) |
| Flanking (702.25) | `DeclareBlocker` pair with a blocker filter (one trigger per instance) | [`FLANKING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L86) | [`FlankingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FlankingAbility.java) |
| Echo (702.30) | step begin (upkeep) with a `CONTROL_SINCE` condition (intervening condition) | [`ECHO`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L64) | [`EchoAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EchoAbility.java) |
| Fading (702.32) | enters replacement for counters plus an upkeep trigger (two abilities) | [`FADING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L82) | [`FadingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/FadingAbility.java) |
| Provoke (702.39) | `DeclareAttacker`; the routine adds a `BlockRequire` check until end of turn (trigger plus a temporary combat check) | [`PROVOKE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L150) | [`ProvokeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ProvokeAbility.java) |
| Storm (702.40) | `Cast` event with a `HISTORY` spell count (cast trigger) | [`STORM`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L186) | [`StormAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/StormAbility.java) |
| Modular (702.43) | enters replacement plus a dies trigger reading LKI counters (two abilities) | [`MODULAR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L129) | [`ModularAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ModularAbility.java) |
| Bushido (702.45) | `DeclareBlocker` for either side (one trigger per instance) | [`BUSHIDO`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L31) | [`BushidoAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BushidoAbility.java) |
| Soulshift (702.46) | dies (zone move to graveyard) with LKI (one trigger per instance) | [`SOULSHIFT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L174) | [`SoulshiftAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SoulshiftAbility.java) |
| Epic (702.50) | resolution creates a `ce` cast ban and a delayed upkeep trigger (static plus delayed trigger) | [`EPIC`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L71) | none |
| Haunt (702.55) | enters or dies, then a haunt link and a second dies trigger (linked abilities) | [`HAUNT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L101) | [`HauntAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/HauntAbility.java) |
| Graft (702.58) | enters replacement plus an enters trigger (two abilities) | [`GRAFT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L97) | [`GraftAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/GraftAbility.java) |
| Ripple (702.60) | `Cast` event (cast trigger) | [`RIPPLE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L166) | [`RippleAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RippleAbility.java) |
| Vanishing (702.63) | enters replacement, upkeep trigger, counter-removed trigger (three abilities) | [`VANISHING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L205) | [`VanishingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/VanishingAbility.java) |
| Frenzy (702.68) | `DeclareBlockers` frame end, over unblocked attackers (one trigger per instance) | [`FRENZY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L94) | none |
| Gravestorm (702.69) | `Cast` event with a `HISTORY` count (cast trigger) | [`GRAVESTORM`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L98) | [`GravestormAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/GravestormAbility.java) |
| Poisonous (702.70) | `DamageDealt` event batch, combat, player recipient (one trigger per instance) | [`POISONOUS`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L147) | [`PoisonousAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PoisonousAbility.java) |
| Champion (702.72) | enters and leaves the battlefield, a linked exile record (linked abilities) | [`CHAMPION`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L35) | [`ChampionAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ChampionAbility.java) |
| Hideaway (702.75) | enters, then a linked face-down exile record (linked abilities) | [`HIDEAWAY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L103) | [`HideawayAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/HideawayAbility.java) |
| Persist (702.79) | dies with an LKI counter condition (intervening condition) | [`PERSIST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L144) | [`PersistAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PersistAbility.java) |
| Exalted (702.83) | `DeclareAttackers` frame end with an attacks-alone filter (506.5) (one trigger per instance) | [`EXALTED`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L78) | [`ExaltedAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ExaltedAbility.java) |
| Cascade (702.85) | `Cast` event (cast trigger) | [`CASCADE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L33) | [`CascadeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/CascadeAbility.java) |
| Annihilator (702.86) | `DeclareAttacker`; defending player per 508.5 (one trigger per instance) | [`ANNIHILATOR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L17) | [`AnnihilatorAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AnnihilatorAbility.java) |
| Battle Cry (702.91) | `DeclareAttacker` (one trigger per instance) | [`BATTLE_CRY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L26) | [`BattleCryAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BattleCryAbility.java) |
| Living Weapon (702.92) | enters (enters trigger) | [`LIVING_WEAPON`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L120) | [`LivingWeaponAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/LivingWeaponAbility.java) |
| Undying (702.93) | dies with an LKI counter condition (intervening condition) | [`UNDYING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L202) | [`UndyingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/UndyingAbility.java) |
| Soulbond (702.95) | enters (either creature), a pair record; bonuses are `ce` statics conditioned on the pair (trigger plus pair state) | [`SOULBOND`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L173) | [`SoulbondAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SoulbondAbility.java) |

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

<details>
<summary>Rule map, every rule id to its home: 28 rows</summary>

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.23-702.23c | Rampage: whenever it becomes blocked, +N/+N for each blocker beyond the first | `gx-core::trigger` with `gx-view::trig_index`, `DeclareBlocker`; the count read at resolution | `index` | partial: printed K:Rampage expands to one AttackerBlocked trigger per line,...; gx unbuilt |
| 702.24-702.24b | Cumulative Upkeep: upkeep: add an age counter, pay the cost per counter or sacrifice | `gx-core::trigger` with `gx-view::trig_index`, step begin (upkeep) | `index` | follows; gx unbuilt |
| 702.25-702.25b | Flanking: whenever blocked by a creature without flanking, that blocker gets -1/-1 | `gx-core::trigger` with `gx-view::trig_index`, `DeclareBlocker` pair with a blocker filter; lowered from card text (`gx-front::lower::ability`, `gx-compile::layout::keyword`; two printed instances refuse `engine:keyword instances`; printed plus granted instances each trigger (113.2c), scenario `printed-and-granted-flanking-each-trigger`, mutant `FlankingOneInstance` (`eng_title_d`); a static granting a bare `Mechanic` `Exalted` ("Clues you control have exalted") lowers to `Change::GrantKeyword(Exalted)` in `gx-front::lower::lanes::m1_l22` and compiles to a layer 6 add-keywords part, test `gx-compile` `sweep_m1l_22`) | `index` | follows; gx follows (1 scn) |
| 702.30-702.30b | Echo: at the first upkeep after it came under your control, pay the echo cost or sacrifice | `gx-core::act::echo`, `gx-core::trigger::cond`, `gx-core::control::trigger` (the echo-due mark and `cond::ECHO`); a printed mana echo cost lowers in `gx-front::lower::mech::kw2::echo` to an upkeep trigger with `Cond::EchoDue`, compiled by `gx-compile::routine::flow::row::echo` and `gx-compile::enter` (the `ECHO` entry flag): scenario `a-real-echo-creature-is-sacrificed-unless-its-echo-is-paid`, mutants `EchoSacrificeDropped`, `EchoEntryFlagDropped` (`cr_compile_r8`) | `index` | follows 1 of 3; n/a 702.30b; gx follows: printed mana echo on real cards (3 scn); a non-mana echo cost refuses `engine:mechanic Echo` |
| 702.32-702.32a | Fading: enters with N fade counters; upkeep: remove one or sacrifice | `gx-core::trigger` with `gx-view::trig_index`, enters replacement for counters plus an upkeep trigger | `index` | follows; gx unbuilt |
| 702.39-702.39b | Provoke: whenever it attacks, you may have target creature untap and block it if able | `gx-core::trigger` with `gx-view::trig_index`, `DeclareAttacker`; the routine adds a `BlockRequire` check until end of turn | `index` | partial: printed Provoke follows (per-line trigger); a granted Provoke (Hunter...; gx unbuilt |
| 702.40-702.40b | Storm: when cast, copy it for each spell cast before it this turn | `gx-core::trigger` with `gx-view::trig_index`, `Cast` event with a `HISTORY` spell count | `index` | follows; gx unbuilt |
| 702.43-702.43b | Modular: enters with N +1/+1 counters; when it dies, you may move its counters to an artifact creature | `gx-core::trigger` with `gx-view::trig_index`: the entry counters plus a dies trigger whose look-back match keeps the +1/+1 counters the source had as it last existed (`gx-core::trigger::carry`, CR 603.10a) in the pending row's amount, read as `Expr::SubjectCountersLki`; printed modular N lowers to the two abilities in `gx-front::lower::mech::kw3::kw4::modular`, the count compiled by `gx-compile::routine::arith` on the source's own leaves row only (`routine::counters_lki`): scenarios `a-real-modular-creature-moves-its-counters-when-it-dies`, `a-real-modular-creature-may-decline-to-move-its-counters`, mutants `DiesCountersReadZero` (`eng_trig`), `ModularNotOptional` (`cr_compile_kw2b`) | `index` | partial: printed Modular follows; a granted AddKeyword$ Modular (Blaster,...; gx partial: printed modular N follows (702.43a, 2 scn); modular—sunburst and granted modular refuse; 702.43b has no scenario |
| 702.45-702.45b | Bushido: whenever it blocks or becomes blocked, +N/+N until end of turn | `gx-core::trigger` with `gx-view::trig_index`: a `DeclareBlocker` row for "blocks" and the declaration's `BLOCKERS_DECLARED` row with a blocker count of at least one for "becomes blocked" (CR 509.3c); printed bushido N lowers to the two triggers in `gx-front::lower::mech::kw3::bushido`, the second compiled by `gx-compile::layout::blocked`: scenarios `a-real-bushido-creature-grows-when-it-becomes-blocked`, `a-real-bushido-creature-grows-when-it-blocks`, mutants `BushidoBlocksOnly`, `BushidoOneShort` (`cr_compile_kw2b`) | `index` | partial: printed K:Bushido expands to the two block triggers; granted Bushido...; gx partial: printed bushido N follows (702.45a, 2 scn); bushido X and granted bushido refuse; 702.45b has no scenario (no real card prints two instances) |
| 702.46-702.46b | Soulshift: when it dies, return a Spirit card with mana value N or less from your graveyard | `gx-core::trigger` with `gx-view::trig_index`, dies (zone move to graveyard) with LKI; the mana value bound lowered by `gx-front::lower::mech`: scenario `a-dying-soulshift-creature-returns-a-spirit-card`, mutant `SoulshiftBoundOneOver` (`cr_compile_kw2b`) | `index` | partial: printed Soulshift follows; a granted Soulshift X (Kodama of the...; gx unproven |
| 702.50-702.50b | Epic: for the rest of the game you can't cast spells; at each upkeep copy this spell | `gx-core::trigger` with `gx-view::trig_index`, resolution creates a `ce` cast ban and a delayed upkeep trigger | `index` | follows; gx unbuilt |
| 702.55-702.55c | Haunt: when it enters or dies, exile it haunting a creature; when that creature dies, the haunt effect | `gx-core::trigger` with `gx-view::trig_index`, enters or dies, then a haunt link and a second dies trigger | `index` | follows; gx unbuilt |
| 702.58-702.58b | Graft: enters with N +1/+1 counters; whenever another creature enters, you may move a counter to it | `gx-core::trigger` with `gx-view::trig_index`, enters replacement plus an enters trigger | `index` | follows; gx unbuilt |
| 702.60-702.60b | Ripple: when cast, reveal the top N cards and cast any with the same name free | `gx-core::trigger` with `gx-view::trig_index`, `Cast` event | `index` | follows; gx unbuilt |
| 702.63-702.63c | Vanishing: enters with N time counters; upkeep: remove one; when the last is removed, sacrifice | `gx-core::trigger` with `gx-view::trig_index`, enters replacement, upkeep trigger, counter-removed trigger | `index` | follows; gx unbuilt |
| 702.68-702.68b | Frenzy: whenever it attacks and isn't blocked, +N/+0 until end of turn | `gx-core::trigger` with `gx-view::trig_index`, `DeclareBlockers` frame end, over unblocked attackers | `index` | follows; gx unbuilt |
| 702.69-702.69b | Gravestorm: when cast, copy it for each permanent put into a graveyard this turn | `gx-core::trigger` with `gx-view::trig_index`, `Cast` event with a `HISTORY` count | `index` | follows; gx unbuilt |
| 702.70-702.70b | Poisonous: whenever it deals combat damage to a player, that player gets N poison counters | `gx-core::trigger` with `gx-view::trig_index`, `DamageDealt` event batch, combat, player recipient | `index` | follows; gx unbuilt |
| 702.72-702.72c | Champion: when it enters, sacrifice it unless you exile another matching permanent; when it leaves, return the exiled card | `gx-core::trigger` with `gx-view::trig_index`, enters and leaves the battlefield, a linked exile record | `index` | follows 2 of 4; not-impl 702.72c: the Championed trigger mode is unregistered...; gx unbuilt |
| 702.75-702.75b | Hideaway: when it enters, look at the top N cards and exile one face down; a later ability may play it | `gx-core::exec` `HIDEAWAY`/`HIDDEN`, a linked face-down exile record; `HIDDEN` asks for its cast once, so a card that cannot be cast (601.2c: no target to choose) is not played and stays in exile face down; the cast turns it face up under its own mark (406.3a, 734.1) (`crates/gx-core/tests/hidden_cast_refused.rs`); `gx-front::lower::mech` the keyword and `gx-compile::routine::hidden` its routine | `op` | partial; gx follows (3 scn); gx partial; 702.75 open subrules: 702.75b |
| 702.79-702.79a | Persist: when it dies with no -1/-1 counters, return it with a -1/-1 counter | `gx-core::trigger` with `gx-view::trig_index`, dies with an LKI counter condition: the row's `cond::SUBJECT_COUNTERS` reads the dying creature's -1/-1 counters before the move is written (`gx-core::trigger::cond`, CR 603.10a), and `PUT_ONTO_BATTLEFIELD` with the owner and counter flags returns the card it became with the counter in the move's batch (`gx-core::exec::library`, CR 122.6, 110.2a); lowered by `gx-front::lower::mech::kw3::kw4::returns`, compiled by `gx-compile::routine::put_counter`: scenario `a-real-persist-creature-returns-once-with-a-counter`, mutants `PersistIgnoresCounters` (`cr_compile_kw2a`), `SubjectCountersReadNone`, `PutCounterDropped` (`eng_keyword`) | `index` | follows; gx follows (1 scn) |
| 702.83-702.83b | Exalted: whenever a creature you control attacks alone, it gets +1/+1 per instance | `gx-core::trigger` with `gx-view::trig_index`, `DeclareAttackers` frame end with an attacks-alone filter (506.5); lowered from card text (`gx-front::lower::mech`, `gx-compile::layout::keyword`; two printed instances refuse `engine:keyword instances`; printed plus granted instances each trigger (113.2c); a static granting a bare `Mechanic` `Exalted` ("Clues you control have exalted") lowers to `Change::GrantKeyword(Exalted)` in `gx-front::lower::lanes::m1_l22` and compiles to a layer 6 add-keywords part, test `gx-compile` `sweep_m1l_22`) | `index` | follows; gx follows (1 scn) |
| 702.85-702.85c | Cascade: when cast, exile cards until a cheaper nonland card; you may cast it free | `gx-core::trigger` with `gx-view::trig_index`, `Cast` event | `index` | follows; gx unbuilt |
| 702.86-702.86b | Annihilator: whenever it attacks, the defending player sacrifices N permanents | `gx-core::trigger` with `gx-view::trig_index`, `DeclareAttacker`; defending player per 508.5 | `index` | follows; gx unbuilt |
| 702.91-702.91b | Battle Cry: whenever it attacks, each other attacking creature gets +1/+0 | `gx-core::trigger` with `gx-view::trig_index`, `DeclareAttacker` | `index` | follows; gx unbuilt |
| 702.92-702.92a | Living Weapon: when it enters, create a 0/0 Germ token and attach this to it | `gx-core::trigger` with `gx-view::trig_index`, enters; the Germ and its attach lowered by `gx-front::lower::mech`: scenario `a-living-weapon-equipment-attaches-to-its-germ`, mutant `LivingWeaponAttachDropped` (`cr_compile_kw2b`) | `index` | follows; gx unproven |
| 702.93-702.93a | Undying: when it dies with no +1/+1 counters, return it with a +1/+1 counter | `gx-core::trigger` with `gx-view::trig_index`, dies with an LKI counter condition: the row's `cond::SUBJECT_COUNTERS` reads the dying creature's +1/+1 counters before the move is written (`gx-core::trigger::cond`, CR 603.10a), and `PUT_ONTO_BATTLEFIELD` with the owner and counter flags returns the card it became with the counter in the move's batch (`gx-core::exec::library`, CR 122.6, 110.2a); lowered by `gx-front::lower::mech::kw3::kw4::returns`, compiled by `gx-compile::routine::put_counter`: scenario `a-real-undying-creature-returns-once-with-a-counter`, mutants `UndyingIgnoresCounters` (`cr_compile_kw2a`), `SubjectCountersReadNone`, `PutCounterDropped` (`eng_keyword`) | `index` | follows; gx follows (1 scn) |
| 702.95-702.95e | Soulbond: pair with another unpaired creature as either enters; paired bonuses while both stay | `gx-core::trigger` with `gx-view::trig_index`, enters (either creature), a pair record; bonuses are `ce` statics conditioned on the pair | `index` | follows; gx unbuilt |

</details>

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/702-keyword-abilities.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/702-keyword-abilities.md) | mostly correct; granted keywords partial | Coverage: printed rampage, provoke, modular, bushido and soulshift follow, but a keyword granted by another card adds no trigger (702.23, 702.39, 702.43, 702.45, 702.46 notes). The champion trigger mode is unregistered (702.72c). |
| Forge | `Keyword` entries in the table | not established | Keywords are expanded into trigger strings when a card is created or a keyword is granted; not read for this doc. |
| XMage | ability classes in the table | not established | Each keyword is a `TriggeredAbility` subclass; epic and frenzy have no class at the pin. |
| phase.rs | `Keyword` enum | not established | Not read for this doc. |

gorge's partial rows share one cause: expansion at card load, not at grant
time. gaussian expands keywords at compile time into the card definition and
expands granted keywords in `chars` (layer 6) from the same table, so a
granted instance gets the same `trig_index` entry.

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| Creature granted bushido 1 by another card: blocks, gets +1/+1 | 702.45a |
| Two instances of exalted: attacking alone gives +2/+2 | 702.83b; `gx-core` test `keyword_instances` (printed plus granted, counters, later loss of abilities) |
| Storm after three spells: three copies, copies are not cast | 702.40a |
| Persist creature with a -1/-1 counter dies: stays in the graveyard | 702.79a |
| Modular creature dies with three counters: LKI count moves to an artifact creature | 702.43a |
| Provoke: the untapped target must block the attacker if able | 702.39a, 509.1c |
| Annihilator in multiplayer: only the player it attacks sacrifices | 702.86a, 508.5a |
| Soulbond: the pair ends when either leaves; bonus gone | 702.95 |

</details>
