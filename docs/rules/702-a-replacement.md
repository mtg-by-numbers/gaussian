# CR 702 (replacement group) Enters and Destruction Replacement Keywords

Six keywords are replacement effects: four change how a permanent enters
(counters as it enters, CR 614.1c), one prevents damage and one replaces
destruction. Each compiles only to `repl_index` entries; ordering among
several applicable ones is the CR 616 procedure of
[replacement and prevention](../hld/07-replacement.md). Design also in
[IR, program and filters](../hld/02-ir-program-filters.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to CR 616 order; Choose when several apply: 9 boxes, coloured steps, decisions and stores.](img/702-a-replacement-1.svg)

| Facet | Read | Written |
|---|---|---|
| stack object spent colours (sunburst) | yes | `Cast` 601.2h |
| `HISTORY` damage to opponents (bloodthirst) | yes | `DamageDealt` |
| `COUNTERS` | no | by the modified enters event |
| `DAMAGE` (umbra armor) | no | cleared by the replacement |

Cost per transition: one `repl_index` probe per enters, damage or destroy
event; empty indexes cost one mask test. No allocation.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md); every keyword here fills only the replacements column (and instances).

<details>
<summary>Full numbers: keywords, 6 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Amplify (702.38) | replacements: an "as enters" reveal choice, +1/+1 counters per revealed card sharing a creature type; instances `independent` | [`AMPLIFY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L16) | [`AmplifyAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AmplifyAbility.java) |
| Sunburst (702.44) | replacements: enters with a +1/+1 or charge counter per colour of mana spent to cast it | [`SUNBURST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L188) | [`SunburstAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SunburstAbility.java) |
| Bloodthirst (702.54) | replacements: enters with N +1/+1 counters if an opponent was dealt damage this turn | [`BLOODTHIRST`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L30) | [`BloodthirstAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BloodthirstAbility.java) |
| Absorb (702.64) | replacements: prevent N of the damage each source would deal to it; instances `independent` | [`ABSORB`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L11) | none |
| Devour (702.82) | replacements: as it enters, sacrifice any number of creatures; counters N per creature; the sacrificed set is remembered | [`DEVOUR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L55) | [`DevourAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DevourAbility.java) |
| Umbra Armor (702.89) | replacements: if the enchanted permanent would be destroyed, remove all damage and destroy this Aura instead | [`UMBRA_ARMOR`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L200) | [`UmbraArmorAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/UmbraArmorAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.38-702.38b | Amplify: as it enters, reveal matching cards from hand for N counters each; instances separate | `gx-front::lower::mech::kw3::pick` lowers `Amplify N` to the face's own entry (`Choose::Amplify`), `gx-compile::enter` to `Entry::amplify`; `gx-core::control::replace::entry::devour` asks one pick list of the hand cards that share a creature type with it, before it enters (CR 614.12a), and raises its +1/+1 counter row by N for each; mutants `PickCountersFlat`, `AmplifyOffersAnyCard` | `index` | follows; gx partial (702.38a built and shown by 2 scn with real Beasts at 4 seats; 702.38b: a second instance refuses) |
| 702.44-702.44b | Sunburst: counters per colour spent, +1/+1 on creatures, charge otherwise | `gx-core::replace` with `gx-view::repl_index`, reads the spent-mana colours recorded on the stack object | `index` | follows; gx unbuilt |
| 702.44c-702.44d | Sunburst: not cast means no counters; mana spent read from the spell as it was cast | stack object `spent_colors` record, kept on the enters event | `event` | follows 1 of 2; not-impl 702.44c: LOUD (coverage gate, through Modular); gx unbuilt |
| 702.54-702.54c | Bloodthirst: enters with N counters if an opponent was dealt damage this turn; bloodthirst X | `gx-front::lower::mech::kw3::bloodthirst` lowers N to the face's own entry with a conditional +1/+1 amount and X to an entry amount of the damage dealt to the opponents (`counted::OPP_DAMAGE`: added up over the living opponents of the player it enters under); `gx-compile::enter` folds it to counter pair 1 under `cond::TURN_HISTORY` with `tally::ANY_OPPONENT` on the damage tally; `gx-core::act::entering::own` tests it as the permanent would enter (CR 614.12); a static that gives it to other permanents is an entry grant under the same condition (`gx-compile::enter`), and a spell that gains it carries the number with its condition, asked as the permanent enters (`gx_prog::enter::under`; scenario `a-real-spell-that-gained-bloodthirst-asks-for-the-damage-as-its-creature-enters`) | `index` | follows; gx follows |
| 702.64-702.64c | Absorb: prevent N damage from each source each time; instances separate | `gx-core::replace` with `gx-view::repl_index`, a prevention entry on proposed `DamageDealt` (CR 120.4b) | `index` | not-impl: SILENT (granted-only in corpus); gx partial: 702.64a follows at the engine (1 scn, a stand-in creature's static prevention of N: `an-absorb-prevents-a-fixed-amount-of-each-damage-event`); open: 702.64c (two instances on one creature suspend the damage op at the CR 616.1 order choice, `DEAL_DAMAGE suspended mid-op`) and the keyword is not lowered |
| 702.82-702.82c | Devour: as it enters, sacrifice creatures for N counters each; devour [type]; "devoured" creatures | `gx-front::lower::mech::kw3::pick` lowers `Devour N` (creatures only) to the face's own entry (`Choose::Devour`), `gx-compile::enter` to `Entry::devour`; `gx-core::control::replace::entry::devour` asks one pick list of the creatures its controller controls, before it enters (CR 614.12a), sacrifices the picks in the entering batch, raises its +1/+1 counter row by N for each and keeps the number on `chosen::DEVOUR_LINK`; mutants `PickCountersFlat`, `DevourSacrificeSkipped` | `index` | follows; gx partial (702.82a built and shown by 2 scn with real creatures at 4 seats; 702.82b: the count is kept, no ability reads it yet; 702.82c: devour [quality] refuses) |
| 702.89-702.89b | Umbra Armor: if the enchanted permanent would be destroyed, instead destroy this Aura and remove its damage | `gx-front::lower::mech` (`Repl::UmbraArmor`), `gx-compile::replace` (`routine::UMBRA_ARMOR`, `filter::HOST`, `qual::DESTROYED`), `gx-core::replace::regen::apply_umbra`; several umbras: the affected player chooses (CR 616.1); mutants `UmbraArmorDropped` (`cr_compile_b`) and `UmbraArmorKeepsAura` (`eng_keyword`) | `index` | partial: two umbra Auras: first chosen, no CR 616.1 choice; gx partial (702.89 partial, 702.89b not-impl: cited, but no mutant row names it; 1 scn: `umbra-armor-replaces-destruction-of-enchanted-permanent`, 4 seats, real Aura cards, CR 616.1 choice and indestructible) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/702-keyword-abilities.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/702-keyword-abilities.md) | mostly correct; absorb absent; umbra armor partial | Coverage: absorb appears only granted in gorge's corpus and is unmodelled; two umbra Auras take the first, with no CR 616.1 choice; sunburst through modular is not implemented (702.44c). |
| Forge | `Keyword` entries in the table | not established | Not read for this doc. |
| XMage | ability classes in the table | not established | Absorb has no XMage class at the pin. |
| phase.rs | `Keyword` enum | not established | Not read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Sunburst creature cast with three colours: three +1/+1 counters | 702.44a |
| Sunburst creature put onto the battlefield without being cast: no counters | 702.44c |
| Bloodthirst 2 after damage to an opponent this turn: two counters | 702.54a |
| Bloodthirst creature cast on a later turn than the damage to an opponent: no counters | 702.54a |
| Absorb 2 against a 3-damage source: 1 dealt | 702.64a |
| Devour 2, three creatures sacrificed: six counters; "devoured" counts three | 702.82a |
| Two umbras on one creature that would be destroyed: its controller picks which umbra is destroyed | 702.89a, 616.1 |

</details>
