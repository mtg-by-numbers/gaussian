# CR 702 (static group) Keyword General Rules and Static Keyword Templates

The group header, 702.1's general rules, and nine keywords that compile to
statics a core check or view reads: targeting bans (hexproof, shroud,
protection), destruction bans (indestructible), attachment rules (enchant),
a casting ban (split second), a characteristic-defining ability (changeling),
the phasing status, and ward, a triggered ability that belongs with
targeting. Design: [IR, program and filters](../hld/02-ir-program-filters.md),
[continuous effects and layers](../hld/06-layers.md),
[replacement and prevention](../hld/07-replacement.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to trig_index: 14 boxes, coloured steps, decisions and stores.](img/702-a-static-1.svg)

| Facet | Read | Written |
|---|---|---|
| `CHARS_ABILITIES` and quality operands | yes | no |
| `PHASING` bit | yes, by every filter | `PhaseOut`, `PhaseIn` |
| stack-zone keyword count (split second) | yes | stack push and pop |

Cost per transition: a targeting check is one mask test per candidate per
`TargetForbid`; protection's prevention is one `repl_index` probe per damage
pair (CR 120). No allocation.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md): sig bit, abilities, statics, replacements, checks, cast options, instances (`independent` or `redundant`, CR 113.2c) and events. A check named here as `AttackForbid`, `BlockForbid` or `TargetForbid` is the kind of the contract's named check (for flying, `BLOCK_EVASION_FLYING` is a `BlockForbid`).

<details>
<summary>Full numbers: keywords, 9 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Enchant (702.5) | target filter for the Aura spell plus an attach-legality filter read by 303.4 and the 704.5m check | [`ENCHANT`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L67) | [`EnchantAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EnchantAbility.java) |
| Hexproof (702.11) | `TargetForbid(self, source controlled by an opponent [with quality])` | [`HEXPROOF`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L102) | [`HexproofAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/HexproofAbility.java) |
| Indestructible (702.12) | flag read by the destroy op and by 704.5g and 704.5h | [`INDESTRUCTIBLE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L109) | [`IndestructibleAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/IndestructibleAbility.java) |
| Protection (702.16) | four checks for one quality filter: `TargetForbid`, attach forbid (state-based), a damage prevention replacement, `BlockForbid` | [`PROTECTION`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L148) | [`ProtectionAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ProtectionAbility.java) |
| Shroud (702.18) | `TargetForbid(self, any)` | [`SHROUD`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L170) | [`ShroudAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ShroudAbility.java) |
| Ward (702.21) | a triggered ability on "becomes the target of an opponent's spell or ability": counter it unless its controller pays | [`WARD`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L207) | [`WardAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/WardAbility.java) |
| Phasing (702.26) | a turn-based action in the untap step plus the phased-out `PHASING` bit; every view treats phased-out objects as absent | [`PHASING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L145) | [`PhasingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PhasingAbility.java) |
| Split Second (702.61) | a `legal` check: while a split-second spell is on the stack, no spells and no non-mana activated abilities | [`SPLIT_SECOND`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L179) | [`SplitSecondAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SplitSecondAbility.java) |
| Changeling (702.73) | a characteristic-defining ability: every creature type, in layer 4 and in every zone | [`CHANGELING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L36) | [`ChangelingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ChangelingAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702 | Group title | none | `definition` | none |
| 702.1 | Keywords name abilities defined in the rules | `gx-compile::keyword` expansion table | `compile` | follows; gx unproven |
| 702.1a | "[Keyword] cost" means only that keyword's variable costs | `gx-ir::cost` keyword-cost tag on the expanded cost | `front` | follows; gx unbuilt |
| 702.1b | A granted keyword's variable is reevaluated continuously | `gx-view::chars` keyword operands as live values (no snapshot) | `view` | unknown: variable-in-granted-keyword reevaluation unchecked; gx unbuilt; gx partial: keyword grants are layer 6 bits and routines; continuous reevaluation of a granted variable is unverified |
| 702.1c | "The same is true for" lists of keywords with variants or counters | `gx-ir::ability` list grant expanded per keyword | `front` | unknown: variable-in-granted-keyword reevaluation unchecked; gx unbuilt; gx partial: list grants of keywords with variants or counters are unverified in `gx-ir::ability` expansion |
| 702.1d | "With [keyword]" means with that ability | signature keyword bit in `gx-compile::filter` | `compile` | follows; gx follows (1 scn) |
| 702.5-702.5b | Enchant: restricts what an Aura targets and can be attached to | `gx-compile::keyword` Aura target and attach filters | `compile` | follows; gx partial (702.5 partial: its subrule 702.5d, the player Aura clause, is partial; 702.5a follows, 1 scn) |
| 702.5c | Enchant: several instances all apply | attach filter is the conjunction of instances | `compile` | n/a: no corpus face prints two enchant instances |
| 702.5d | Enchant: player Auras target and attach only to players | attach filter object kind | `filter` | follows; gx partial (the Aura spell's player target and its attachment as it resolves are built, `gx-compile::mech` `Keyword::EnchantPlayer`, scenario `a-curse-cast-on-an-opponent-acts-only-in-that-players-upkeep`; the player it is attached to is the one of "casts a spell", "is dealt damage" and "loses the game", `gx-core::trigger::host::enchanted`; entering without a cast, 303.4f, and the attach op's refusal of the other kind, 303.4j, are unbuilt) |
| 702.11-702.11a | Hexproof: a static ability | `gx-compile::keyword` sig bit | `compile` | none; gx follows (1 scn) |
| 702.11b-702.11d | Hexproof: permanents, players, "hexproof from [quality]" | `gx-front::lower::mech::with_quality` lowers the quality, printed or granted, to `Keyword::HexproofFrom`, `gx-compile::mech` compiles it to the colour (including monocoloured, multicoloured and colourless in bits 5..=7, 105.2a-c) and card-type masks `Program::hexproof_from` serves; a grant carries the colour byte alone and layer 6 keeps it for the object (`chars_spill_kind::GRANTED_HEXPROOF`; a granted card type refuses); `gx-core::target` `TargetForbid` check, and its player branch reading a seat's active `HEXPROOF` rule (`gx-core::control::player_rules`) before a seat is offered; hexproof from a card type is checked again on resolution, against the stack object's source, live or last known | `check` | none; gx follows, the player half on `scenarios/702/a-player-with-hexproof.scn` |
| 702.11e | Hexproof: losing hexproof loses every "hexproof from" | `gx-view::chars` ability-removal rule (layer 6) removes every "hexproof from" with it; scenario `losing-hexproof-loses-hexproof-from` (an Aura's `lose-keyword hexproof` static; engine point `hexproof-loss-keeps-hexproof-from`, mutant `HexproofLossKeepsHexproofFrom`) (scenario word only: no gx-front lowering emits `Op::RemoveKeywords` for a real card yet) | `view` | partial: scenario-word only, no real-card producer; gx follows (1 scn) |
| 702.11f-702.11h | Hexproof: shorthand forms and redundancy | `gx-compile::keyword` expands to one check per quality; scenarios `hexproof-from-blocks-matching-opponent-spells` (702.11f, two qualities) and `hexproof-from-each-colour-blocks-every-colour` (702.11g, each colour), mutant `HexproofFromIgnored` | `compile` | none; gx follows (3 scn) |
| 702.12-702.12c | Indestructible: not destroyed by effects or lethal damage; redundant instances | `gx-core::exec` `DESTROY`, `gx-core::exec::sets::move_set` (cause destroy) and `control::sba` read the keyword bit | `check` | follows; gx follows (4 scn) |
| 702.16-702.16a | Protection: a static ability "from [quality]" | `gx-front::lower::mech` lowers a colour quality to a colours mask (702.16a) and any other quality (one that names a type reaches cards and spells outside the battlefield too, an exception to 109.2) it can read (a subtype, a card type, a mana value, a colour count, an object kind, the chosen type or colour, a union of them) to `gx-ir::filter::Filter`; `gx-compile::keyword` sets the bit, and `gx-compile::mech` sets bit 6 of the face's protection byte (bit 7 too when a quality reads the protected permanent's entry choice, 607.2) and compiles the quality onto `Row::protection_filters`, which `RealBook::protection_filters` serves and `gx-view::chars::protect` reads with the choice filled in by each of the four protection checks; a granted protection from colours (an effect's or a static's `GrantKeyword`) is an `AddKeywords` part with the colours at `PROTECTION_ARG` (`gx-compile::layout::granted_bits`, crate tests `keyword_grant`; mutant `GrantedProtectionColourless`), a granted quality that is not a colour is compiled to the program's granted-quality table (`gx-compile::granted_protection`, `Program::granted_protection_filter`), its id in the part's `arg` bits 56 to 63 and the filtered flag in the colours byte; layer 6 records the id in the object's grant chain and `gx-view::chars::protect` tests it on the cold path (scenario `a-granted-protection-from-a-quality-blocks-targeting-and-damage`); a static grant whose quality reads its granter's entry choice (607.2d) resolves "from the chosen colour" inline to a WUBRG bit in layer 6 (`gx-view::chars::chosen`) or records `(id, marks)` under `chars_spill_kind::GRANTED_PROTECTION_CHOSEN` for `gx-view::chars::protect` (`a-real-granted-protection-from-the-chosen-colour-protects-all-matching`, `a-real-granted-protection-from-creatures-of-the-chosen-type-protects-all-matching`); a resolving-effect grant reading a choice or a contextual quality still refuses `engine:granted protection quality` | `compile` | none; gx partial (702.16 partial: its subrules 702.16f, 702.16g, 702.16i are partial and 702.16k, 702.16n, 702.16p unbuilt; 702.16a follows, 1 scn) |
| 702.16b | Protection: can't be targeted by matching spells or abilities | `gx-core::target` `TargetForbid` check | `check` | none; gx follows (2 scn); gx follows: scenarios `protection-from-a-colour`, `protection-from-the-chosen-type` |
| 702.16c-702.16d | Protection: matching Auras, Equipment, Fortifications can't attach and fall off | attach filter, enforced by `gx-core::control::sba` (704.5m, 704.5n) | `check` | none; gx follows (2 scn) |
| 702.16e | Protection: damage from matching sources is prevented | `gx-core::replace` phase 1 built-in prevention on `DamageDealt` (always on, no index entry) | `check` | none; gx follows (1 scn); gx follows: scenarios `protection-prevents-damage`, `protection-from-a-creature-type` |
| 702.16f | Protection: can't be blocked by matching creatures | `BlockForbid` check in the combat solver | `check` | none; gx follows (1 scn); gx follows: scenarios `protection-from-a-colour`, `protection-from-a-creature-type` |
| 702.16g-702.16k | Protection: shorthand forms, "from everything", "from a player" | `gx-compile::keyword` expands to one quality filter each; "from the chosen player" and "from each of your opponents" are filters on who controls the source, the second with the player whose static or effect it is (`gx-view::chars::granted`) | `compile` | unknown: protection from a player not located; gx partial: follows (3 scn); 702.16k: scenario `a-real-permanent-with-protection-from-your-opponents-keeps-it-under-one-of-them` and those beside it; a player with protection from a player is unbuilt |
| 702.16m | Protection: redundant instances | one check per distinct quality | `compile` | none; gx follows (1 scn); gx follows: scenario `protection-from-two-colours-twice` |
| 702.16n-702.16p | Protection: "this effect doesn't remove" exceptions for Auras and other permanents | attach filter exception operand | `filter` | unknown: "doesn't remove" Auras not located; gx unbuilt |
| 702.18-702.18b | Shroud: can't be the target of spells or abilities; redundant instances | `gx-core::target` `TargetForbid` check | `check` | follows; gx follows (2 scn) |
| 702.21-702.21b | Ward: triggered counter-unless-paid on becoming a target; the ward cost is carried whole: a compact mana code, else the program's ward table; a life cost is its own code, paid through one life leg; ward cost timing | `gx-core::trigger` `BecameTarget` entry in `gx-view::trig_index`; `gx-core::trigger::layer6::ward_codes` reading `gx-view::chars::layer6_trace` (the granted ward codes as the layer-6 walk applied them); `gx-core::trigger::keyword::ward_life` (the life legs); a real card's printed ward cost: `gx-front::lower::ability::ward`, `gx-compile::mech` (`Mech::ward`, `Mech::ward_life`), `RealBook::ward_cost`, `RealBook::ward_costs` and `RealBook::ward_life` | `index` | follows 1 of 3; unknown 702.21b: ward {X} timing not located; gx partial: follows (4 scn); no scenario cites 702.21b |
| 702.26-702.26a | Phasing: untap-step phase in and out | `gx-front::lower::mech` lowers `Phasing` to `Keyword::Phasing`, `gx-compile::layout::keyword_bit` sets `kw::PHASING`; `gx-core::control::step` untap prelude emits `PhaseOut` and `PhaseIn` | `frame` | follows; gx follows (9 scn), the store controller is kept while it is out (`gx-core::control::follow`): `scenarios/702/a-real-card-with-phasing-phases-out-at-its-controllers-untap-step.scn` |
| 702.26b-702.26c | Phasing: phased-out status; treated as nonexistent | `PHASING` bit on the object; `gx-view::chars` and every filter skip it; attached-to reads skip a phased-out permanent; a waiting trigger about one, and an ability of one, takes its size, its counters and whom it attacked from its last-known row, written as it phases out ([08](../hld/08-triggers.md)); the combat check removes a phased-out combatant in the batch of its `PhaseOut` (506.4); a destroy, sacrifice, exile or `MOVE_SET` skips a phased-out permanent (`gx-core::exec` `DESTROY`/`SACRIFICE`/`EXILE` and `MOVE_SET`, `gx-core/tests/move_set_destroy.rs`) | `view` | follows; gx follows (8 scn): `scenarios/702/a-phased-out-permanent-is-not-destroyed-or-exiled.scn` |
| 702.26d | Phasing: no zone change or control change | `PhaseOut` write-set excludes `ZONE` and `CONTROLLER`; no incarnation bump; a copy, a designation and an effect "until it leaves the battlefield" go on | `event` | follows; gx follows (8 scn) |
| 702.26e-702.26f | Phasing: continuous effects still apply on return; may expire meanwhile | `gx-view::ce` keeps the affected set; durations expire normally, and a "for as long as" one ends as the permanent it tracks phases out (`gx-view::ce::durations`); `PHASE_IN` phases a permanent in mid-turn | `view` | follows; gx follows (9 scn): `scenarios/702/a-real-control-effect-ends-as-its-source-phases-out.scn` |
| 702.26g | Phasing: an attachment that phases out with its host phased out indirectly and waits for the host, while one that phased out on its own phases in at its own controller's untap step; the same for what is attached to an attachment | one walk over the attachments at any depth and in any number (`gx-core::control::phasing::attached`); the attachment cascade of `PHASE_OUT` and the untap walk stage `Designate` of the `phased_indirect` fact (`gx_state::facts`, D-ARCH1) in the same `PhaseOut` batch and `Undesignate` with every `PhaseIn`; `PHASE_IN` (`gx-core::exec::status`), its attachment cascade and the untap walk read that one bit | `event` | follows; gx follows (11 scn): `scenarios/702/a-real-aura-on-an-equipment-phases-out-and-in-with-the-equipped-creature.scn` |
| 702.26h-702.26i | Phasing: an attachment with phasing that would phase out both ways phases out indirectly; phasing neither attaches nor unattaches, so it returns attached | `PhaseOut` cascades to attachments in the same batch with the `phased_indirect` bit; `PhaseIn` emits no `Attach` or `Unattach` | `event` | follows; gx follows (2 scn) |
| 702.26j | Phasing: no attach or unattach triggers | `PhaseOut` and `PhaseIn` emit no `Attach` or `Unattach` events (`On::Unattached` exists in `gx-view::trig_index` and does not fire on `PhaseOut`/`PhaseIn`) | `event` | partial: proven as no `Attach`/`Unattach` event on phase out or phase in (`On::Unattached` exists in `gx-view::trig_index` and does not fire on `PhaseOut`/`PhaseIn`); gx follows (1 scn) |
| 702.26k | Phasing: a departing owner's phased-out permanents leave too | `gx-core::control::game` player departure | `frame` | follows; gx follows (1 scn) |
| 702.26m | Phasing: a skipped untap step skips phasing | untap prelude runs only inside the untap step | `frame` | follows; gx follows (1 scn) |
| 702.26n | Phasing: what phased out under a player who left | `gx-core::control::phasing::leaver_turn_passed`, called where a departed seat's turn is passed over (`control::leave::would_begin`), sets the fact `PHASE_IN_AFTER_LEAVER`; the next untap step reads it, and control follows layer 2 from then on (`gx-core::control::follow`; `a-phased-out-creature-a-leaver-had-taken-can-attack-in-its-owners-turn`); one that no player in the game controls is exiled while it is out (CR 800.4c; `a-phased-out-permanent-with-no-controller-left-is-exiled`) | `frame` | follows; gx follows (4 scn): `scenarios/702/a-phased-out-permanent-returns-after-its-controller-leaves.scn` |
| 702.26p | Phasing: redundant instances | sig bit, instances `redundant` | `compile` | follows; gx follows (1 scn) |
| 702.61-702.61c | Split second: no casting or non-mana activation while it is on the stack; triggers and special actions still happen | `gx-front::lower::mech` lowers `SplitSecond` to `Keyword::SplitSecond`, `gx-compile::layout::keyword_bit` sets `kw::SPLIT_SECOND`; `gx-core::legal` stack check over a stack-zone keyword count | `check` | follows; gx follows (2 scn): `scenarios/702/a-real-card-with-split-second-blocks-spells-and-activations.scn` |
| 702.73-702.73a | Changeling: has every creature type in all zones | `gx-front::lower::lanes::m1p_kw` lowers the characteristic-defining static to `Keyword::Changeling`, `gx-compile::mech` sets the signature bit; `gx-view::chars` layer 4 characteristic-defining entry in `ce`, read as the entering face's keyword by entry-grant matching (`gx-core::act::entering::grant`) | `view` | follows; gx follows (2 scn) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/702-keyword-abilities.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/702-keyword-abilities.md) | mostly correct; some not established | Coverage: hexproof's "from" removal path and protection from a player are not located (702.11e, 702.16k notes); phasing helpers unchecked (702.26f, k, n). |
| Forge | `Keyword` entries in the table | not established | Keywords are enum entries whose behaviour is spread over targeting, attachment and damage code; not read for this doc. |
| XMage | ability classes in the table | not established | Each keyword is a static ability class consulted by targeting and damage code; not read for this doc. |
| phase.rs | `Keyword` enum on objects | not established | Not read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 11 rows</summary>

| Scenario | Proves |
|---|---|
| Hexproof creature targeted by its controller's spell: legal; by an opponent's: not offered | 702.11b |
| Losing hexproof also loses hexproof from blue | 702.11e |
| Protection from red: red Aura falls off as a state-based action; red damage prevented; red creature can't block it | 702.16c, 702.16e, 702.16f |
| Indestructible creature with lethal damage stays | 702.12b |
| Destroy-set spell (`MOVE_SET` cause destroy) spares an indestructible creature and excludes it from the "this way" count (`scenarios/702/a-destroy-set-spares-an-indestructible-member.scn`) | 702.12b, 701.8a, 400.7j |
| Phased-out creature: its Aura phases out with it and returns attached; no attach trigger | 702.26g, 702.26i, 702.26j |
| Split second on the stack: only mana abilities and triggers | 702.61b |
| Changeling card in the library counts as a Goblin for a search | 702.73a |
| Changeling entering meets a subtype entry grant: it is every creature type (`scenarios/614/an-entry-grant-counts-a-changeling.scn`) | 702.73a |
| Ward {2} triggered by an opponent's targeted spell, unpaid: spell countered | 702.21a |
| Two wards on one spell, activated or triggered ability, the first unpaid: the second still asks the controller of what was countered (`scenarios/702/a-second-ward-trigger-still-asks-after-the-first-countered-the-spell.scn`, `scenarios/702/a-second-ward-trigger-still-asks-after-the-first-countered-the-ability.scn`, `scenarios/702/a-second-ward-trigger-still-asks-after-the-first-countered-a-triggered-ability.scn`) | 702.21a, 118.12a, 608.2h |
| Ward hears a spell whose target an effect changed as its controller's, whoever chose, and not for a target left as it was (`gx-core::trigger::becomes_target::changed`; `scenarios/702/a-real-ward-hears-an-opponents-spell-its-controller-aimed-at-it.scn`, `a-real-ward-does-not-hear-a-target-that-was-left-as-it-was`, `two-warded-targets-that-trade-places-are-not-heard-again`) | 702.21a, 115.7d |
| Ward an Aura gives is heard as the target is chosen, though the caster sacrifices that Aura for the spell (`scenarios/601/an-aura-that-gives-ward-is-sacrificed-for-the-spell-that-targets-its-host.scn`) | 702.21a, 601.2c |
| Ward - pay 2 life: the payer loses 2 life and the spell resolves; a payer at 1 life cannot pay and the spell is countered; its controller targeting it pays nothing (`scenarios/702/ward-pay-life-counters-unless-paid.scn`) | 702.21a, 119.4 |

</details>
