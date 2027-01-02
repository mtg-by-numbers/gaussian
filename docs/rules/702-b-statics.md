# CR 702 (statics group) Static, Replacement and Combat Keyword Templates

Eleven keywords are statics, entry replacements or combat checks. Each
compiles to one of four things a core mechanism already has: a `ce` entry
in a layer, a `repl_index` entry on entering the battlefield, a check the
combat solver models (`BlockForbid`, a minimum blocker count, an attack
cost), or a value in `chars` that damage reads. Design:
[layers](../hld/06-layers.md), [replacement](../hld/07-replacement.md),
[combat](../hld/10-combat.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to DEAL_DAMAGE results stage: 11 boxes, coloured steps, decisions and stores.](img/702-b-statics-1.svg)

| Facet | Read | Written |
|---|---|---|
| `CHARS_PT`, `CHARS_ABILITIES` signature bits | yes, by skulk, menace, decayed checks | no |
| `COUNTERS` (+1/+1) | yes, by unleash's block check | entry replacements |
| active seat | yes, by living metal's layer 4 condition | no |
| `LINK` (tribute paid, enlist X) | yes, by the linked trigger | at entry, at attack |

Cost per transition: a check is one mask test per pair at declaration; a
layer entry is refreshed only when its condition's facet is dirty (living
metal: on turn change). Entry replacements cost one `repl_index` probe per
entering object. No allocation.

## Keywords

<details>
<summary>Full numbers: keywords, 11 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Unleash (702.98) | replacement: optional +1/+1 counter on entry; check: `BlockForbid(self, any)` while it has a +1/+1 counter | [07 replacement](../hld/07-replacement.md), [10 combat](../hld/10-combat.md) | [`UNLEASH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L204) | [`UnleashAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/UnleashAbility.java) |
| Tribute (702.104) | replacement on entry: a chosen opponent decides on N +1/+1 counters; `tribute paid` link bit read by "if tribute wasn't paid" triggers | [07 replacement](../hld/07-replacement.md), [08 triggers](../hld/08-triggers.md) | [`TRIBUTE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L198) | [`TributeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/TributeAbility.java) |
| Menace (702.111) | signature bit; check: minimum blockers 2 in the block solver | [10 combat](../hld/10-combat.md) | [`MENACE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L125) | [`MenaceAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MenaceAbility.java) |
| Devoid (702.114) | characteristic-defining static, layer 5: colourless, in every zone | [06 layers](../hld/06-layers.md) | [`DEVOID`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L56) | [`DevoidAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DevoidAbility.java) |
| Skulk (702.118) | check: `BlockForbid(self, blocker power > self power)` | [10 combat](../hld/10-combat.md) | [`SKULK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L171) | [`SkulkAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SkulkAbility.java) |
| Riot (702.136) | replacement on entry: choose a +1/+1 counter, else a layer 6 haste grant | [07 replacement](../hld/07-replacement.md), [06 layers](../hld/06-layers.md) | [`RIOT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L165) | [`RiotAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RiotAbility.java) |
| Decayed (702.147) | check: `BlockForbid(any, self)` (can't block); trigger on self attacking: delayed sacrifice at end of combat | [10 combat](../hld/10-combat.md), [08 triggers](../hld/08-triggers.md) | [`DECAYED`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L50) | [`DecayedAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DecayedAbility.java) |
| Enlist (702.154) | optional attack cost (508.1g): tap a non-attacking creature you control; linked trigger: +X/+0 where X is that creature's power | [10 combat](../hld/10-combat.md), [08 triggers](../hld/08-triggers.md) | [`ENLIST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L69) | [`EnlistAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EnlistAbility.java) |
| Ravenous (702.156) | replacement: enters with X +1/+1 counters; trigger on entry: if X is 5 or more, draw a card | [07 replacement](../hld/07-replacement.md), [08 triggers](../hld/08-triggers.md) | [`RAVENOUS`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L154) | [`RavenousAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/RavenousAbility.java) |
| Living Metal (702.161) | static, layer 4: an artifact creature during your turn | [06 layers](../hld/06-layers.md) | [`LIVING_METAL`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L119) | [`LivingMetalAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/LivingMetalAbility.java) |
| Toxic (702.164) | parameter N in a layer-6 grant's `arg` byte, summed with the printed value into a total at the `DEAL_DAMAGE` results stage (CR 613.1f) | [10 combat](../hld/10-combat.md) | [`TOXIC`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L193) | [`ToxicAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ToxicAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.98 | Unleash: group title | `gx-front::lower::mech::kw3::unleash` lowers the `Mechanic` ability to an entry with `Choose::Unleash` (no keyword bit: the signature bits are full, so the check reads the entry's mark) | `compile` | follows; gx partial: 702.98a's four scenarios pass and the ledger credits them |
| 702.98a | Unleash: optional counter on entry; can't block while it has a +1/+1 counter | `gx-compile::enter` sets `gx_prog::enter::Entry::unleash`; `gx-core::act::entering::own` stages the `UNLEASH` mark (asked before the counter replacements, like riot's) and a +1/+1 row that `gx-core::control::replace::entry` lowers when the answer declines; `gx-core::control::combat::block` leaves a creature out of the blockers while `gx-core::chosen::unleash_bars_block` holds (the mark and a +1/+1 counter now) unless `ch_flag::LOST_ALL` is set on its chars entry (`control::combat::rule::may_block`); mutants `MayBlockWithUnleash`, `DeclineStillAddsCounter`, `BlocksAfterCounterLost`, `UnleashOutlivesAbility` (`rules_scn_702_unleash`) | `index` | partial; gx partial (4 scn, mutant-killed) for the choice, the block check and a creature that lost all abilities (it may block). Left: a creature that loses only unleash (a layer 6 ability loss of one ability) still can't block while it has a counter, as the mark outlives the ability: it needs a signature bit read through the layers, a layout change that needs the owner; and a proof that the bar returns once a lose-all effect ends with the counter still on (the corpus has no synthetic def beside an oracle def) |
| 702.104 | Tribute: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.104a | Tribute: a chosen opponent may add N counters as it enters | `gx-front::lower::mech::kw3::pick` lowers `Tribute N` to the face's own entry (`Choose::Tribute`), `gx-compile::enter` to `Entry::tribute`; `gx-core::control::replace::entry::tribute` asks the controller to choose an opponent (none asked when one is left), then asks that opponent, before it enters (CR 614.12a); mutants `ControllerAnswers`, `CountersWhenDeclined` | `index` | follows; gx follows (2 scn with a real creature at 4 seats, mutant-killed) |
| 702.104b | Tribute: "if tribute wasn't paid" | `gx-front::lower::flow` lowers the state to `Cond::TributeNotPaid`, `gx-compile::routine::flow::row::tribute` to the row `cond::TRIBUTE_UNPAID`, which reads the tribute mark (`chosen::TRIBUTE_LINK`) the entry stage left on the permanent; mutant `UnpaidReadsPaid` | `filter` | follows; gx follows (2 scn with a real creature at 4 seats, mutant-killed) |
| 702.111 | Menace: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (2 scn) |
| 702.111a-702.111b | Menace: an evasion ability; blocked only by two or more | minimum-blockers check in `gx-core::control::combat` solver (509.1c) | `check` | follows; gx follows (6 scn) |
| 702.111c | Menace: redundant instances | keyword bit | `compile` | follows; gx follows (2 scn) |
| 702.114 | Devoid: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (1 scn) |
| 702.114a | Devoid: a colourless characteristic-defining ability everywhere | face colours baked colourless at compile time (layer 0) in `gx-compile::layout` / `gx-compile::tokens`; granted devoid refused in `gx-front` and `gx-compile` (`engine:granted devoid`); under the top of a merged permanent it still makes it colourless (702.140e, `gx-view::chars::copy`) | `compile` | follows; gx follows (1 scn) |
| 702.118 | Skulk: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (2 scn) |
| 702.118a-702.118b | Skulk: an evasion ability; not blockable by greater power | `BlockForbid` in `gx-core::control::combat` solver on `CHARS_PT` | `check` | follows; gx follows (3 scn) |
| 702.118c | Skulk: redundant instances | keyword bit | `compile` | follows; gx follows (2 scn) |
| 702.136 | Riot: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unbuilt |
| 702.136a | Riot: a +1/+1 counter on entry, or haste | `gx-front::lower::mech::kw3::riot` lowers it to the face's entry (`Choose::Riot`, `gx_prog::enter::Entry::riot`); `gx-core::act::entering::own` stages a `RIOT` mark (object-lifetime link `0x7F5C`) and one +1/+1 row; the `gx-core::control::replace` read-ahead stage asks it before phase 1 (so a replacement of the entering counters modifies the chosen counter, CR 614.12) and lowers the row when haste is chosen; `gx-view::ce::riot` gives a mark answered haste a built-in layer-6 haste entry (`BUILTIN_RIOT_HASTE_ROUTINE`), an effect, not an ability; scenarios `a-real-riot-creature-enters-with-a-counter-or-haste`, `a-real-riot-choice-comes-before-a-counter-doubler`, mutants `RiotAlwaysCounter` (`cr_compile_a`), `RiotHasteIgnored`, `RiotHasteKeepsCounter`, `RiotAskedAfterReplacements` (`eng_backfill`) | `index` | follows; gx follows (2 scn): `scenarios/702/a-real-riot-choice-comes-before-a-counter-doubler.scn` |
| 702.136b | Riot: instances work separately | none built | `compile` | follows; gx unbuilt: a face with two riot instances refuses `engine:enter riot twice` in `gx-compile::enter` (one mark holds one choice) |
| 702.147 | Decayed: group title | `gx-compile::keyword` keyword row (`Keyword::Decayed`, signature bit `decayed`); `gx-front::lower::mech` lowers the `Mechanic` ability, so a token's or card's decayed reaches the bit | `compile` | follows; gx follows (2 scn) |
| 702.147a | Decayed: can't block; sacrificed at end of combat after attacking | `gx-core::control::combat::block` leaves a `kw::DECAYED` creature out of the blockers; `gx-core::control::combat::attack::observe` pends `DECAYED_ATTACK` (`gx-core::trigger::keyword::decayed_attacks`) for each declared attacker with the bit, and resolving it creates the once-only delayed end-of-combat sacrifice (`DECAYED_SAC`, `gx-core::trigger::resolving`), which does nothing once another player controls the creature (`gx-core::trigger::inherent::rider_move`, 701.21a; the Ring's, 701.54c, is `RING_EOC_SAC` and tells whoever controls the blocker); one trigger per attacker whatever its instances (702.147 has no instances rule; a second sacrifice finds nothing, 113.2c), a second printed instance is dropped by `gx-front::lower::dedup::keyword_redundant`; mutants `MayBlockWithDecay`, `NoSacrificeTrigger`, `AnyAttackerSacrificed`, `SacksStolen` (`rules_scn_702_decayed`) | `check` | follows; gx follows (8 scn) |
| 702.154 | Enlist: group title | `gx-compile::keyword` keyword row | `compile` | deviates: No reflexive trigger, X frozen; gx follows |
| 702.154a-702.154b | Enlist: optional attack cost tapping a non-attacker; linked +X/+0 trigger | `gx-core::control::combat` solver attack cost (508.1g); linked-ability record (`LinkSet`) (607.2h) for X | `frame` | deviates: No reflexive trigger, X frozen; gx partial (no scenario cites 702.154b): X is read as the trigger resolves, from the last known information of a creature that left (`a-creature-tapped-for-enlist-that-left-still-gives-the-power-it-had`), and a power below 0 gives nothing (CR 107.1b; `a-creature-tapped-for-enlist-with-power-below-zero-gives-nothing`) |
| 702.154c | Enlist: enlists; not itself | attack cost leg filter excludes self and attackers; an ability that hears it: `gx-core::act::acts_on`, as the creature is tapped | `filter` | deviates: No reflexive trigger, X frozen; gx follows: `scenarios/702/a-real-attacker-that-enlists-a-creature-scries.scn` |
| 702.154d | Enlist: instances independent; each trigger reads its own payment | keyword `independent`, one linked-ability record per instance | `compile` | deviates: No reflexive trigger, X frozen; gx partial: no test has a creature with two instances |
| 702.156 | Ravenous: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (5 scn): `scenarios/702/a-real-ravenous-creature-bounced-and-cast-smaller-first-trigger-keeps-five.scn` |
| 702.156a | Ravenous: enters with X counters; draw if X is 5 or more | `gx-core::replace` entry counters; trigger on entry reading the cost plan X | `index` | follows; gx follows (5 scn): `scenarios/702/a-real-ravenous-creature-bounced-and-cast-smaller-first-trigger-keeps-five.scn` |
| 702.161 | Living metal: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.161a | Living metal: an artifact creature during your turn | `gx-view::ce` layer 4 entry gated on the active seat | `view` | follows; gx unbuilt |
| 702.164 | Toxic: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (3 scn): `scenarios/702/a-granted-toxic-gives-poison-with-combat-damage.scn` |
| 702.164a-702.164b | Toxic N; total toxic value | `gx-view::chars` printed value plus `gx-core::act::toxic` replaying the layer-6 grants (sum of instances, `AddKeywords` bits 56 to 63; CR 613.1f); two equal printed instances both lower and add up (`gx-front` tests `two_equal_toxic_instances_both_lower_on_a_card`, `two_equal_toxic_instances_both_lower_on_a_token`; `gx-compile` test `two_toxic_one_instances_total_two`) | `view`, `op` | follows; gx follows |
| 702.164c | Toxic: combat damage to a player also gives poison equal to the total | `gx-core::exec` `DEAL_DAMAGE` results stage ([120](120-damage.md)) | `op` | follows; gx follows (7 scn): `scenarios/702/a-real-activated-grant-adds-toxic-to-toxic-creatures-only.scn` |

## How the reference engines do it

![Statics group: keywords (of 11) each engine names: gorge all ids follow 10, Forge Keyword 11, XMage class 11, phase.rs Keyword 11.](img/702-b-statics-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`validateBlockers`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/combat.go), [`applyEnlist`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/enlist.go), [`applyUnleashReplacement`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/unleash.go) | follows 26 of 33 ids, deviates 5 | Enlist deviates on every id: no linked triggered ability, and X is frozen when the cost is paid rather than read on resolution. |
| Forge | [minimum blockers](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/staticability/StaticAbilityCantAttackBlock.java#L405) | menace correct | The block-count range starts at one and becomes two when the attacker has the menace keyword, before static block restrictions narrow it further. |
| XMage | [`MenaceAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MenaceAbility.java#L19) | menace correct | A static ability wrapping a "can't be blocked by one" effect with a minimum of two, read by combat's block validation. |
| phase.rs | [`min_blockers_required_from_precomputed`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/combat.rs#L8386) | menace correct | The minimum starts at one, rises to two for menace, then takes the maximum with the block-restriction statics gathered once per declaration. |

All three read menace the same way gaussian does: a minimum blocker count
taken as the maximum over every source, so two menace-like effects never
add. gaussian keeps that and moves the count into the solver's pair graph.

## Scenarios

<details>
<summary>Full numbers: scenarios, 12 rows</summary>

| Scenario | Proves |
|---|---|
| Menace attacker, one possible blocker: no legal block with it alone | 702.111b |
| Skulk 2/2 attacker: a 3/3 can't block it, a 2/2 can | 702.118b |
| Decayed creature among the defender's creatures is not offered a block; a decayed attacker is sacrificed when end of combat begins, after its damage; a decayed creature that stays home and a plain attacker are not; two decayed attackers are each sacrificed; one another player has taken is not, and one taken and given back is | 702.147a |
| Unleash cast twice, the counter taken then declined: a 6/4 then a 5/3; with the counter chosen it is not given a block, and once the counter is removed it is | 702.98a |
| Tribute not paid: the "if tribute wasn't paid" trigger resolves | 702.104b |
| Devoid card in the hand is colourless for a "nonblack card" discard | 702.114a |
| Enlist a 4/4: the attacker gets +4/+0; the 4/4 is pumped before resolution, X reads the new power | 702.154a |
| Living metal Vehicle attacks on its controller's turn uncrewed; on an opponent's turn it is not a creature and can't block | 702.161a |
| A banner grants toxic 2: combat damage gives two poison | 702.164a |
| Printed toxic 1 plus a banner granting toxic 2: combat damage gives three poison | 702.164b |
| Printed toxic 2 under a newer lose-all-abilities effect gives none; a newer banner granting toxic 1 gives one | 702.164a-b, 613.6 |
| Two toxic instances (1 and 2): combat damage gives three poison | 702.164b-c |

</details>
