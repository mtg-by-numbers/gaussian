# CR 702 (costs group) Alternative, Additional and Reducing Costs

Fourteen keywords change what a spell costs or how it is paid. Each compiles
to one or more **cast options** that the `Cast` frame lists at CR 601.2b,
plus, where the keyword says so, a flag on the stack object, a cast trigger
or an enters trigger. No keyword here adds a frame: the 601.2b, 601.2f and
601.2h stages of `Cast` are the only places they act. Design:
[casting, activating and resolving](../hld/05-cast-resolve.md),
[IR, program and filters](../hld/02-ir-program-filters.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to conditions and triggers read flags: 11 boxes, coloured steps, decisions and stores.](img/702-a-costs-1.svg)

| Facet | Read | Written |
|---|---|---|
| `ZONE` of the card, `HISTORY` (prowl) | yes | no |
| `TAPPED` (convoke, conspire), graveyard (delve) | yes | by the payment events |
| stack object option flags | yes, by conditions | `Cast` 601.2b |

Cost per transition: one `Choose` per option offered at 601.2b; `cast_cand`
lists a card once per cast option it can use. No allocation.

## Keywords

Each *Expands to* entry is written in the columns of the keyword expansion contract in [IR, program and filters](../hld/02-ir-program-filters.md): sig bit, abilities, statics, replacements, checks, cast options, instances (`independent` or `redundant`, CR 113.2c) and events. A check named here as `AttackForbid`, `BlockForbid` or `TargetForbid` is the kind of the contract's named check (for flying, `BLOCK_EVASION_FLYING` is a `BlockForbid`).

<details>
<summary>Full numbers: keywords, 14 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Forge `Keyword` | XMage class |
|---|---|---|---|
| Buyback (702.27) | additional-cost cast option; resolution routine ends with "to hand" instead of "to graveyard" | [`BUYBACK`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L32) | [`BuybackAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BuybackAbility.java) |
| Kicker (702.33) | additional-cost cast options (one per kicker cost, multikicker a count); a `kicked` flag per cost on the stack object read by conditions | [`KICKER`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L113) | [`KickerAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/KickerAbility.java) |
| Morph (702.37) | an alternative-cost cast option "face down" (CR 708) plus a special action to turn face up for the morph cost; megamorph adds a +1/+1 counter | [`MORPH`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L131) | [`MorphAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MorphAbility.java) |
| Affinity (702.41) | a cost reduction static over a filter count | [`AFFINITY`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L12) | [`AffinityAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/AffinityAbility.java) |
| Entwine (702.42) | additional-cost cast option that selects every mode | [`ENTWINE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L70) | [`EntwineAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EntwineAbility.java) |
| Splice (702.47) | a cast option on another spell: reveal and add this card’s text and cost while it stays in hand | [`SPLICE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L178) | [`SpliceAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/SpliceAbility.java) |
| Offering (702.48) | a flash-like permission plus an alternative cost reduction by sacrificing a matching permanent | [`OFFERING`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L138) | [`OfferingAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/OfferingAbility.java) |
| Convoke (702.51) | a payment option: tapping untapped creatures pays generic or a matching colour | [`CONVOKE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L42) | [`ConvokeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ConvokeAbility.java) |
| Replicate (702.56) | additional-cost cast option paid any number of times, then a cast trigger copies the spell per payment | [`REPLICATE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L163) | [`ReplicateAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ReplicateAbility.java) |
| Delve (702.66) | a payment option: exiling cards from the graveyard pays generic mana | [`DELVE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L52) | [`DelveAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DelveAbility.java) |
| Evoke (702.74) | an alternative-cost cast option plus an enters trigger "if evoked, sacrifice" | [`EVOKE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L76) | [`EvokeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/EvokeAbility.java) |
| Prowl (702.76) | an alternative-cost cast option gated by a turn history test (a matching creature dealt combat damage to a player) | [`PROWL`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L152) | [`ProwlAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ProwlAbility.java) |
| Conspire (702.78) | additional-cost cast option (tap two untapped creatures sharing a colour) plus a cast trigger that copies | [`CONSPIRE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L41) | [`ConspireAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/ConspireAbility.java) |
| Overload (702.96) | an alternative-cost cast option that rewrites "target" to "each" in the routine | [`OVERLOAD`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L140) | [`OverloadAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/OverloadAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.27 | Buyback: group title | `gx-front::lower::mech::kw2::buyback` lowers real cards; scenario `a-real-bought-back-spell-returns-to-its-owners-hand` (`BuybackRiderDropped`) | `compile` | follows; gx follows on real cards (1 scn) |
| 702.27a | Buyback: optional additional cost; the spell returns to hand as it resolves | `gx-front::lower::mech::kw2::buyback` lowers real cards to the kicker family's `Casting::Kicker` or `Casting::KickerCost` (mana, or a sacrifice with an optional mana part; a discard or life buyback cost stays refused by name, `engine:mechanic Buyback`) and `Casting::BuybackRider` (`gx-compile::casting` `Rows.rider` = `rider::BUYBACK` on the face's one kick record, served as `Program::alt_rider`); `gx-core::control::cast::kick` asks the optional cost at 601.2b; as the spell resolves `gx-core::control::cast::origin::rider::leave` sends a resolved spell with kick bit 0 paid to its owner's hand instead of the graveyard (`control::resolve::finish`); scenarios `a-real-bought-back-spell-returns-to-its-owners-hand` (`BuybackRiderDropped`), `a-real-buyback-spell-cast-without-its-buyback-cost-goes-to-the-graveyard` (`BuybackIgnoresPayment`) and `a-real-bought-back-spell-that-does-not-resolve-goes-to-the-graveyard` (`BuybackIgnoresResolution`) | `decision` | follows; gx follows on real cards (3 scn) |
| 702.33-702.33c | Kicker: optional additional costs, "and/or", multikicker | title 702.33 observed by scenarios `a-kick-with-no-legal-kicked-only-target-is-not-offered` and `a-kicked-only-target-is-chosen-only-when-kicked`, mutant `KickDeadEndUnchecked`; `gx-core::control::cast::kick` stage-1 cast options before modes at 601.2b, `CostPlan.addl` and `StackWord` pool 3 (`FLAGS`), counted for multikicker; lowering: `gx-front::lower::mech` (`Kicker`, `Multikicker` to `Casting::Kicker`, `Casting::Multikicker`), `gx-compile::casting` (`flag::KICK`, `flag::MULTI` records, one multikicker a face and never beside a kicker); a kicker whose cost sacrifices permanents (an optional mana part, then one sacrifice of a constant count; other non-mana kicker costs stay refused by name, `engine:mechanic Kicker`): `gx-front::lower::kicker_branch` lowers the `CostBranch` cost to `Casting::KickerCost`, `gx-compile::casting` (`kick_cost`) to a `flag::KICK` record whose `alt` leg is `leg::SACRIFICE`, and `gx-core::control::cast::kick_cost` offers the kick only while the caster controls enough permanents to sacrifice and `cast::costs` (stage `COSTS`, routed from `TOTAL`) pays it, one `Choose` per permanent (118.3, 601.2h) | `decision` | follows; gx follows (3 scn) |
| 702.33d-702.33g | Kicker: kicked status, linked abilities, targets only when kicked | `gx-core::exec` `GET` props `KICKS`, `KICK_0`, `KICK_1` from `cast_flags` bits 0 to 9 (kept onto the battlefield and copied by `CopyStack`; a departed object reads its kicks from LKI, including `PendingLki` when a permanent leaves before `TriggerPut`); `gx-core::trigger::cond` `cond::KICKED` for intervening-if trigger rows and for a kicked entry's conditional counters (`Entry::pair1_if`, 614.1c; scenario `if-kicked-a-real-creature-enters-with-counters`) (its value a kick-bit mask for one kicker, 702.33f); lowering: `gx-front::lower::flow` ("kicked" to `Cond::Kicked`, "kicked with its {cost} kicker" to `Cond::KickedWith(n)`, `n` the face's kicker with that cost), `gx-compile::routine::flow` (`GET` of `KICKS`, `KICK_0`, `KICK_1`); "the number of times it was kicked": `gx-front::lower::arith` to `Value::Kicks`, `gx-compile::routine` `GET` of `KICKS`; 702.33g kicked-only targets: `gx-front::lower::kicker_branch` lowers a kicker `CostBranch` (paid and unpaid spells) to `If(Kicked, paid, unpaid)` with each extra paid target a `TargetKind::KickedOnly` slot after the always targets, `gx-compile::layout::kicked` compiles it as its base with `Target.kicked_only` (refusing `compile:kicked target order`, `outside kick`, `in modes`, `divided`, `outside a spell`, `with gift`, and `engine:kicked target with` under a kicker index), and `gx-core::control::cast::announce` (`targets_for`, `unkicked_mask`) announces it only when the spell was kicked, offers no kick whose kicked-only target has no candidate, and marks its register dead at resolution of an unkicked spell; 702.33g mutants (engine points in `gx-core::control::cast::announce`): `unkicked-announces-kicked-target` killed by `an-unkicked-spell-announces-no-kicked-only-target`, `kick-dead-end-unchecked` killed by `a-kick-with-no-legal-kicked-only-target-is-not-offered`; a kicked-only target that reads an earlier one ("another target ...") is judged by `candidates::feasible::joint::feasible_at` and the kick list offers none the answer would refuse, `kick-dead-end-reads-no-targets` killed by `a-real-kicker-spell-whose-second-target-excludes-the-first-is-not-offered-kicked-with-one-creature`; an unkicked spell lists its targets over `targets_for` only, `unkicked-lookahead-reads-kicked-target` killed by `a-real-kicker-spell-unkicked-lists-its-first-target-though-a-kicked-one-has-no-choice` | `op` | follows; gx follows (13 scn) |
| 702.33h | Kicker: sticker kicker | `gx-compile::keyword` kicker plus an additional-cost static | `compile` | unknown: sticker kicker (Unfinity) not checked; gx unbuilt; gx n/a: sticker kicker (Un-set stickers), not modelled |
| 702.37-702.37d | Morph and megamorph: casting face down as a 2/2 for {3} | `gx-core::control::cast` face-down cast option (CR 708.4); morph and megamorph lower (`gx-front::lower::mech` to `Keyword::Morph`, `Keyword::Megamorph`), compile (`gx-compile::mech`, `Mech::morph` and `Mech::megamorph`), and are served by `RealBook` (`Program::has_face_down_cast`, `Program::morph_cost`, `Program::is_megamorph`); `gx-core::control::special` puts one +1/+1 counter on a megamorph permanent in the same batch as `TurnFaceUp` when turned up via its megamorph cost, and none when turned up by an effect or by a cloaked card's mana cost (702.37b; scenarios `a-real-megamorph-creature-turns-face-up-with-a-counter`, `a-megamorph-creature-turned-face-up-by-effect-gets-no-counter`; mutants `MegamorphNoCounter`, `MegamorphManaWayAddsCounter`) | `frame` | partial; gx follows (5 scn); gx partial; 702.37 open subrules: 702.37c-702.37f |
| 702.37e-702.37g | Morph: turning face up as a special action; X in the morph cost | `gx-core::control::special` `turn_up_cost` reads `Program::morph_cost` (the morph cost), else the mana cost; `TurnFaceUp` event | `event` | follows 2 of 3; n/a 702.37g: cross-reference to 708; gx follows 702.37e (1 scn); gx partial: real cards serve no `morph_cost` until `RealBook` does (702.37a-d); open subrules: 702.37f |
| 702.41-702.41b | Affinity: costs {1} less for each matching permanent; instances are cumulative | `gx-core::control::cast::affinity` (card type or layer-4 subtype, CR 205.3), summed with the spell's own reduction (601.2f) | `op` | follows; gx follows (1 scn); gx follows 702.41, 702.41b (affinity-reduces-by-each-matching-permanent) |
| 702.42-702.42b | Entwine: pay to choose all modes of a modal spell | `gx-core::control::cast` mode choice 601.2b with an entwine cost | `decision` | follows; gx unbuilt |
| 702.47-702.47e | Splice: splice onto a subtype: reveal, pay, add the effect; the card stays in hand | `gx-core::control::cast` splice step at 601.2b; spliced routine appended | `frame` | follows; gx unbuilt (#3498) |
| 702.48-702.48c | Offering: cast any time you could cast an instant by sacrificing a matching permanent, reducing the cost | `gx-core::control::cast` cast option with a sacrifice cost and a reduction | `op` | follows; gx unbuilt |
| 702.51-702.51b | Convoke: tap creatures to help pay; not an alternative or additional cost | `gx-core::control::cast::convoke` (`flag::TAP_PAY` payment actions in `control::pay` and affordability in `cast`); lowering: `gx-front::lower::mech` (`Convoke` to `Casting::Convoke`), `gx-compile::casting` (`flag::TAP_PAY` record, deduplicated for 702.51d) | `op` | follows; gx partial (702.51 partial: its subrule 702.51c, the convoked-creature record, is unbuilt; 702.51a-702.51b follow, 1 scn); gx follows 702.51b (convoke-taps-creatures-to-pay) |
| 702.51c | Convoke: a creature tapped to pay for mana in a spell's total cost this way is said to have convoked that spell | `gx-core::control::cast::convoke` (convoked-creature record) | `op` | follows; gx unbuilt |
| 702.51d | Convoke: multiple instances are redundant | `gx-compile::casting` (`flag::TAP_PAY` deduplication) | `compile` | follows; gx follows |
| 702.56-702.56b | Replicate: pay any number of times; copy once per payment | `gx-core::control::cast` counted cast option plus a cast trigger in `trig_index` | `index` | follows; gx unbuilt |
| 702.66-702.66c | Delve: exile graveyard cards to pay generic mana; not an additional cost | `gx-core::control::cast::delve` (`flag::DELVE`: one window action in `control::pay` posing one `OBJECT` pick list of the caster's graveyard cards, `control::choose::object`; affordability in `cast`); lowering: `gx-front::lower::mech` (`Delve` to `Casting::Delve`), `gx-compile::casting` (`flag::DELVE` record, deduplicated for 702.66c); scenario `delve-exiles-graveyard-cards-to-pay` (`DelveIgnored`, `DelveAsReduction`) | `op` | follows; gx follows (1 scn) |
| 702.74-702.74a | Evoke: alternative cost; sacrificed on entering when evoked | `gx-front::lower::mech::kw2::evoke` lowers real cards to `Casting::AlternativeCost` (`lower::casting::alternative`; a cost part that family does not take refuses by its name) and an enters trigger whose intervening "if" is `Cond::AltCostPaid`: the row tests `cond::ALT_PAID` and the routine re-tests `GET #ALT_PAID` (`gx-compile::routine::flow::row::alt`), both reading the alternative cost `gx-core::control::cast::origin` designates on the spell (`facts::ALT`), carried to the permanent; scenarios `a-real-evoked-creature-is-sacrificed-after-its-enters-trigger` (`EvokeTriggerDropped`) and `a-real-evoke-creature-cast-for-its-mana-cost-stays` (`EvokeIfDropped`, `AltPaidCondIgnored`) and `an-evoked-creature-another-player-controls-is-sacrificed-by-that-player` (`EvokeSacrificerIsYou`: the sacrifice names the source's current controller, `PlayerRef::ControllerOf(Source)`, compiled by `gx-compile::routine::sacrifice`) | `frame` | follows; gx follows on real cards (2 scn) |
| 702.76-702.76a | Prowl: alternative cost if a creature of a shared type dealt combat damage to a player this turn | `gx-core::control::cast` cast option with a `HISTORY` condition | `check` | follows; gx unbuilt |
| 702.78-702.78b | Conspire: tap two creatures sharing a colour as you cast; copy the spell | `gx-core::control::cast` cast option plus a cast trigger in `trig_index` | `index` | follows; gx unbuilt |
| 702.96-702.96c | Overload: alternative cost; the text’s "target" becomes "each" | `gx-core::control::cast` cast option selecting the overloaded routine compiled beside the normal one | `compile` | follows; gx unbuilt |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`crcoverage/702-keyword-abilities.md`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/crcoverage/702-keyword-abilities.md) | mostly correct | Coverage: every id of these keywords that gorge rows follows except sticker kicker (702.33h, unknown) and the overload subrules gorge has no row for. |
| Forge | `Keyword` entries in the table | not established | Costs are `SpellAbility` variants built from keyword strings; not read for this doc. |
| XMage | ability classes in the table | not established | Alternative costs are `AlternativeSourceCosts` classes, additional costs `OptionalAdditionalCost`; not read for this doc. |
| phase.rs | `Keyword` enum | not established | Not read for this doc. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 10 rows</summary>

| Scenario | Proves |
|---|---|
| Kicked spell with a kicked-only target: target chosen only when kicked | 702.33g |
| Unkicked spell announces no kicked-only target; the other target resolves alone | 702.33g |
| A kick whose kicked-only target has no legal candidate is not offered | 702.33g |
| Multikicker paid three times: the count is read at resolution | 702.33c |
| Morph creature turned face up in response: special action, no stack | 702.37e |
| Affinity for artifacts with three artifacts: {3} less, never below the colored part | 702.41a |
| Convoke with a green creature pays {G} | 702.51a |
| Delve exiles two cards: the spell's mana value is unchanged | 702.66a |
| Evoked creature: enters, sacrifice trigger, its enters trigger also resolves | 702.74a |
| Overloaded spell has no targets and affects each matching object | 702.96 |

</details>
