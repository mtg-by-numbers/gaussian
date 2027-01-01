# CR 702 (faces group) Keywords That Choose a Face, a Shape or a Pile

Six keywords decide which characteristics a spell or permanent uses: both
halves of a split card (fuse), an Aura shape (bestow), a merged pile
(mutate), a second set of mana cost and P/T (prototype), the back face
(More Than Meets the Eye) or a face-down profile (disguise). Each is a
`cast_as` value or an alternative cost of the `Cast` frame plus a row or
patch that [copies and faces](../hld/11-copy-faces.md) already holds;
none adds a run-time mechanism of its own. Design: also
[casting and resolving](../hld/05-cast-resolve.md),
[layers](../hld/06-layers.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 702 from keyword in IR to chars view: 9 boxes, coloured steps, decisions and stores.](img/702-b-faces-1.svg)

![Flow for CR 702 from BestowedSpell to Creature: 3 boxes, coloured steps, decisions and stores.](img/702-b-faces-2.svg)

| Facet | Read | Written |
|---|---|---|
| object face state (`cast_as`, face-down profile) | yes, by `chars` layer 1 | at 601.2a and by `TurnFaceUp` |
| bestowed face (face 1 of a `Layout::Bestow` card), `ATTACH` | yes, by `chars` and by the 704.5m check | 601.2a; `SetFace` `BESTOW_END` at resolution (702.103e) and in the SBA pass (702.103f) |
| pile record | yes, by `chars` (731) | `SetFace` (merge) |

Cost per transition: zero beyond the `chars` refresh of the object whose
face state changed; a bestowed Aura's SBA exception is one layout read per
704.5m candidate. No allocation: face rows are in the program, piles are
fixed store records.

## Keywords

<details>
<summary>Full numbers: keywords, 6 rows</summary>

| Keyword | Expands to (`gx-compile::keyword`) | Core topic | Forge `Keyword` | XMage class |
|---|---|---|---|---|
| Fuse (702.102) | cast option: from the hand only, cast both halves (`cast_as = fused`); total cost = both mana costs; routine = left then right | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`FUSE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L95) | none by name |
| Bestow (702.103) | cast option: face 1 of a `Layout::Bestow` card, the bestowed Aura row (Aura, enchant creature, not a creature, the bestow cost as its cost, the card's mana value), shown by the spell and the permanent while bestowed; ceasing to be bestowed is `SetFace` `BESTOW_END` (face 0 up) | [05 casting](../hld/05-cast-resolve.md), [06 layers](../hld/06-layers.md), [11 copies and faces](../hld/11-copy-faces.md) | [`BESTOW`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L28) | [`BestowAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/BestowAbility.java) |
| Mutate (702.140) | cast option: alternative cost `alt=Mutate` with a target (non-Human creature, same owner); resolution merges into a pile record, over or under | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`MUTATE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L133) | [`MutateAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MutateAbility.java) |
| Prototype (702.160) | cast option: `cast_as = prototype`, the prototype face row (mana cost, colour, P/T) on the stack and battlefield | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`PROTOTYPE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L149) | [`PrototypeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/PrototypeAbility.java) |
| More Than Meets the Eye (702.162) | cast option: alternative cost, cast converted (back face up, `cast_as = transformed`) from any zone the card can be cast from | [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`MORE_THAN_MEETS_THE_EYE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L130) | [`MoreThanMeetsTheEyeAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/MoreThanMeetsTheEyeAbility.java) |
| Disguise (702.168) | cast option: cast face down as a 2/2 with ward {2} (face-down profile disguise); special action: turn face up for the disguise cost | [04 control stack](../hld/04-control-stack.md), [05 casting](../hld/05-cast-resolve.md), [11 copies and faces](../hld/11-copy-faces.md) | [`DISGUISE`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/keyword/Keyword.java#L57) | [`DisguiseAbility`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/keyword/DisguiseAbility.java) |

</details>

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 702.102 | Fuse: group title; observed by scenario `fuse-is-not-offered-from-a-graveyard`, mutant `FuseFromAnyZone` | real cards: `gx-front::lower::mech` lowers the mechanic to `Keyword::Fuse`; `gx-compile::layout::compile_card` sets face 0's `split` byte and builds the fused spell row (`layout::fused`) | `compile` | follows; gx follows (1 scn) |
| 702.102a | Fuse: cast both halves of a split card from the hand | `gx-core::control::cast::faces`: `options` offers face 0 as `cast_as::FUSED` after the halves when `Program::split_flags` has `split::FUSE`, and `list_card` lists it from a hand only; a cast during a resolution offers it from a hand only too (`gx-core::control::resolve::begin_cast::options_of`) | `decision` | follows; gx follows (3 scn) |
| 702.102b | Fuse: combined characteristics | `gx-view::chars` face 0, the combined split row (709.4), read for the stack object cast as `FUSED`; scenario `fuse-the-fused-spell-has-the-combined-mana-value`, mutant `FusedOneHalfChars` | `view` | follows; gx follows (1 scn) |
| 702.102c | Fuse: total cost includes both mana costs | `gx-core::control::cast` total cost (601.2f) of face 0's spell, whose cost is both halves' | `op` | follows; gx follows (2 scn; engine points `fused-listing-left-cost-only` and `fused-payment-left-cost-only` of `eng_split` kill `fuse-needs-the-mana-of-both-halves` and `fuse-a-fused-spell-pays-both-costs-and-resolves-left-then-right`; producer `gx-compile::layout::fused::fuse` keeps face 0's combined cost) |
| 702.102d | Fuse: left half's instructions, then the right's | `gx-core::control::resolve::fused`: the `Resolve` frame runs face 1's routine, then (`flag::RIGHT_HALF`, the right half's dead bits in `half_dead`) face 2's, over one targets run; each half's effect parts and shields are looked up by its own routine (`Exec::half_routine`) | `op` | follows; gx follows (6 scn) |
| 702.103 | Bestow: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.103a | Bestow: cast bestowed for the bestow cost | `gx-front::lower::mech::kw3::bestow` lowers the mechanic to `Keyword::Bestow` and gives the card `Layout::Bestow`; `gx-compile::bestow::keyword` records the cost and `gx-compile::bestow::face` builds face 1, the bestowed Aura whose cost is the bestow cost (`gx-bench::real::faces` serves it); `gx-core::control::cast::faces::options` lists the card as face 0 or face 1 (a cast during a resolution is not offered bestowed: hold brief RS-702-103-followups); scenario `a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature`, mutant `BestowLowersAsNormal` (`cr_compile_c`) | `decision` | follows; gx follows (1 scn): `scenarios/702/a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature.scn` |
| 702.103b | Bestow: the spell becomes an Aura with enchant creature until it stops being bestowed | `gx-compile::bestow::face`: face 1 is an enchantment with the subtype Aura and no creature type, attach byte Aura, enchant creature and one target "creature"; its mana value and colours are the card's; `gx-view::chars::printed_face` reads face 0's abilities for it; scenario `a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature`, mutant `BestowedFaceStaysCreature` (`cr_compile_c`) | `view` | follows; gx follows (1 scn): `scenarios/702/a-real-bestow-card-cast-bestowed-is-an-aura-spell-that-enchants-a-creature.scn` |
| 702.103c | Bestow: a copy of a bestowed spell is bestowed | bestowed bit is part of the copiable values patch ([11](../hld/11-copy-faces.md)) | `table` | follows; gx unbuilt |
| 702.103d | Bestow: castability judged on the bestowed characteristics | `gx-view::cast_cand` reads the bestowed row | `check` | follows; gx unbuilt |
| 702.103e | Bestow: illegal target at resolution, resolves as a creature spell | `gx-core::control::resolve::bestow`: the 608.2b recheck of a bestowed spell (face 1) with no legal target emits `SetFace` `BESTOW_END` (face 0 up) and resolves it as a permanent spell; scenario `a-real-bestowed-spell-whose-target-is-gone-resolves-as-a-creature`, mutant `BestowIllegalTargetRemoved` (`eng_faces`) | `frame` | follows; gx follows (1 scn): `scenarios/702/a-real-bestowed-spell-whose-target-is-gone-resolves-as-a-creature.scn` |
| 702.103f | Bestow: unattached or illegally attached, it becomes unattached and stops being bestowed instead of going to the graveyard | `gx-core::control::sba::bestow`: the 704.5m candidate that is a bestowed Aura (face 1) stages `Unattach` when attached and `SetFace` `BESTOW_END` instead of the move; scenarios `a-real-bestowed-aura-whose-creature-dies-becomes-a-creature`, `a-real-bestowed-aura-on-an-illegal-creature-becomes-an-unattached-creature`, mutant `BestowedAuraToGraveyard` (`eng_faces`) | `check` | follows; gx follows (2 scn): `scenarios/702/a-real-bestowed-aura-on-an-illegal-creature-becomes-an-unattached-creature.scn` |
| 702.103g | Bestow: phased in unattached, it stops being bestowed | `gx-core::control::sba::bestow` (the same 704.5m exception: a permanent phased in unattached is a 704.5m candidate); scenario `a-real-phased-in-unattached-bestowed-aura-becomes-a-creature` (the Aura phases out and in by scenario ops), mutant `BestowedAuraToGraveyard` (`eng_faces`) | `check` | follows; gx follows (1 scn): `scenarios/702/a-real-phased-in-unattached-bestowed-aura-becomes-a-creature.scn` |
| 702.140 | Mutate: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.140a | Mutate: alternative cost targeting a non-Human creature with the same owner | `gx-core::control::cast` 601.2b alternative cost with a target slot | `decision` | follows; gx follows (6 scn): `scenarios/702/a-real-card-cast-from-the-graveyard-for-its-mutate-cost-merges.scn`; the keyword compiles to an offered face with a target of its own (`gx-compile::bestow`, layout `MUTATE`); `Casting::YardMutate` offers that face alone from the graveyard |
| 702.140b | Mutate: illegal target, it resolves as a creature spell | `gx-core::control::resolve` 608.3b branch | `frame` | follows; gx follows (2 scn): `scenarios/702/a-real-card-cast-from-the-graveyard-for-its-mutate-cost-whose-creature-is-gone-enters.scn`; the spell drops the layout and resolves as a creature spell (`control::resolve::bestow`) |
| 702.140c | Mutate: legal target, merge over or under into one permanent | `gx-state::event` `SetFace` (merge) writes the pile record; owner's choice in `control::choose` | `event` | deviates: over-or-under merge placement diverges; gx follows (33 scn): `scenarios/702/a-real-ability-counts-how-often-a-creature-that-left-had-mutated.scn`; `control::resolve::mutate` asks for over or under and stages `SetFace` (merge); merging with a creature under a copy effect takes the copied values |
| 702.140d | Mutate: "whenever this creature mutates" | `trig_index` on `SetFace` (merge) | `index` | partial: Merged permanent takes top card plus all abilities, keyword abilities and an under card's; gx follows (31 scn): `scenarios/303/a-real-aura-exiled-by-a-creature-that-mutated-enters-on-a-creature-there.scn`; `On::Mutates` hears the merge |
| 702.140e | Mutate: all abilities of every component; other characteristics from the top | `gx-view::chars` pile rule (731) | `view` | partial: Merged permanent takes top card plus all abilities, keyword abilities and an under card's; gx follows (27 scn): `scenarios/613/a-real-card-merged-over-a-clone-has-the-abilities-of-what-it-copies.scn`; `chars::ability_faces` walks every component, and `act::entering::own::value_entry` those of a copy as it enters |
| 702.140f | Mutate: effects on the mutating spell apply to the merged permanent | `LINK` from the spell ObjRef to the pile's ObjRef | `table` | partial: Merged permanent takes top card plus all abilities, keyword abilities and an under card's; gx unbuilt |
| 702.160 | Prototype: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx follows (a-prototyped-permanent-has-the-alternative-characteristics) |
| 702.160a | Prototype: cast with the secondary mana cost, power and toughness | `gx-core::control::cast` 601.2a face choice `prototype` (719.3); proven by scenario + mutant `FacesIgnored` (`scenarios/719/`) | `decision` | follows; gx follows (1 scn) |
| 702.162 | More Than Meets the Eye: group title | `gx-compile::keyword` keyword row | `compile` | none; gx n/a: group title |
| 702.162a | More Than Meets the Eye: cast converted for its cost | `gx-core::control::cast` 601.2b alternative cost, `cast_as = transformed` | `decision` | follows; gx unbuilt |
| 702.168 | Disguise: group title | `gx-compile::keyword` keyword row | `compile` | follows; gx unproven |
| 702.168a-702.168c | Disguise: cast face down as a 2/2 with ward {2}; you can't normally cast a card face down | `gx-core::control::cast` face-down cast with `face_down::DISGUISE` (708.4, 702.168b, `PushSpell` operand `c` bits 16-23) served by `Program::face_down_profile` (`RealBook` from `Mech::morph.1`, D-M2); `gx-core::trigger::keyword::initial_ward` enforces ward `{2}`; scenario `a-disguised-creature-has-ward-two`, mutant `DisguiseCastPlainProfile` | `decision` | partial; gx partial (1 scn); open subrules: 702.168c |
| 702.168d | Disguise: turn face up for its disguise cost as a special action | `gx-core::control::special` `turn_face_up` (`Program::morph_cost`, `Program::morph_flex`); `TurnFaceUp` event | `decision` | follows; gx partial (702.168d not-impl: cited, but no mutant row names it; 1 scn) |
| 702.168e | Disguise: X in the disguise cost is shared with other abilities | `LINK` value X written by the special action | `table` | follows; gx unbuilt |
| 702.168f | Disguise: refers to 708 | none | `definition` | follows; gx unbuilt |

## How the reference engines do it

![Faces group: keywords (of 6) each engine names: gorge all ids follow 5, Forge Keyword 6, XMage class 5, phase.rs Keyword 6.](img/702-b-faces-3.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`mutatePlaceAsk`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/mutate.go), [`resolveMutate`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/mutate.go), [`bestowCost`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/bestow.go) | follows 21 of 31 ids, partial 6, deviates 1 | Mutate: the over-or-under placement deviates (702.140c); the merged permanent takes the top card and all abilities but only some trigger kinds of the cards under it (702.140d-f). Bestow and disguise follow. |
| Forge | [merged-card transform](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L679) | mutate partial; merge model correct | A mutated permanent keeps its merged cards as a list on the host card; transforming the permanent flips every transformable component with one new timestamp, as 731 and 712 ask. How triggers of the under cards are kept was not read. |
| XMage | [`PermanentImpl.mutate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L749), [`applyMutate`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L776) | mutate partial | The mutating card is moved to the outside-the-game zone and its abilities are copied onto the existing permanent; when placed over, the top card's name, cost, colour and types are copied over the permanent's own fields. The pile exists only as id lists, so the cards under it are not on the battlefield as CR 731 describes. |
| phase.rs | [`AlternativeCastKeyword::Mutate`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/types/game_state.rs#L12413) | not established | Mutate, bestow, prototype and More Than Meets the Eye are alternative-cast variants in one enum; the merge path was not read. |

What gaussian takes: Forge's component list (our pile record) and its
"transform every component" rule; what it avoids: XMage's copying of
characteristics into the permanent's fields, which a later copy effect or
layer 1 change would read wrongly.

## Scenarios

<details>
<summary>Full numbers: scenarios, 7 rows</summary>

| Scenario | Proves |
|---|---|
| Fuse from the hand: both halves, one spell, combined mana value; fuse from the graveyard: not offered | 702.102a-c |
| Bestowed Aura whose creature dies: it stays on the battlefield as a creature | 702.103f |
| Bestowed spell whose target became illegal: resolves as a creature | 702.103e |
| Mutate under: the top creature keeps its name and P/T and gains the mutating card's abilities | 702.140c, 702.140e |
| Mutate target gains hexproof from an opponent in response: resolves as a creature spell | 702.140b |
| Prototype cast: the permanent is the prototype colour and P/T; in the graveyard it is the normal card | 702.160a |
| Disguise face-down 2/2 targeted by an opponent: ward {2} triggers | 702.168b |

</details>
