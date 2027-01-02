# CR 712 to 714 Double-Faced Cards, Meld Cards and Substitute Cards

A double-faced card is a face table with a front and a back row; a meld card
(its own group, 713, since the 2026-11-06 pin) is a front row and a share of a
melded row. Which face is up is the object's face index, changed only by
`SetFace` (transform) and `SetFace` (convert) events whose checks
enforce 712.7, 712.12a, 712.13, 701.27d and 701.27e. Meld is not built yet
(#90): no meld card lowers, the `MELD` op has no exec arm, and nothing
writes a pile, so every 713 row below that needs a meld card is `gx unbuilt`. Hidden-zone
sameness (712.5, 713.4) and substitute cards (714) are `gx-view::seat_view`: a
seat never learns more than a card back. Mechanism:
[copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

At the 2026-11-06 pin, meld left 712 for a new group 713, every later group in
713 to 733 moved up by one, and the transform rules that sat in 712 (instant
face, entering transformed, "as this transforms", not a new object) moved to
701.27 and 701.28. The rows below carry the gorge verdicts of the old ids they
replace.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 712 | Group title | none | `definition` | none |
| 712.1 | A double-faced card has a full face on each side; two kinds, nonmodal and modal; meld is no longer one | `gx-compile::layout` dfc and mdfc layouts | `compile` | n/a: definitional |
| 712.2, 712.2a-712.2c | Nonmodal double-faced cards and their face symbols | `gx-compile::layout` dfc layout; symbols are print only | `definition` | n/a: definitional |
| 712.3, 712.3a-712.3c | Modal double-faced cards and their symbols and hint bars | `gx-compile::layout` mdfc layout; symbols are print only | `definition` | n/a: definitional |
| 712.4 | Anyone allowed to look at the card may see both faces | `gx-view::seat_view` | `view` | n/a: physical |
| 712.5 | Double-faced cards in hidden zones must look like other cards | `gx-view::seat_view` hidden objects carry no face data | `view` | n/a: physical |
| 712.6 | Each face has its own characteristics | `gx-front::lower::faces::judge_card` lowers both faces of a real transform or modal card; `gx-compile::layout::compile_card` one row per face; `gx-bench::real::faces` serves each face's row; scenario `a-transformed-permanent-shows-its-back-face`, mutant `FacesIgnored` | `compile` | follows; gx follows (1 scn): `scenarios/712/a-transformed-permanent-shows-its-back-face.scn` |
| 712.6a | Outside the battlefield and stack: front face only | `gx-state::zone` `ZoneMove` resets the face index | `event` | partial: back-face spell leaving the stack keeps its face |
| 712.6b | A nonmodal spell is front face up on the stack unless cast transformed or converted | `gx-view::chars` `CHARS_BASE` read reads the face index; scenario `a-card-cast-transformed-has-its-back-face-on-the-stack`, mutant `TransformedCastShowsFront` (back face only; the mana-value sentence is checked by the scenario but no mutant claims it) | `view` | follows; gx follows (1 scn): `scenarios/712/a-card-cast-transformed-has-its-back-face-on-the-stack.scn` |
| 712.6c | A permanent front face up has only front characteristics | `gx-view::chars` `CHARS_BASE` read | `view` | follows; gx follows (1 scn): `scenarios/712/a-double-faced-card-shows-its-front-face.scn` |
| 712.6d | Back face up: back characteristics; mana value from the front | `gx-view::chars` `CHARS_BASE` read back row with the front's cost for mana value | `view` | follows; gx follows |
| 712.6e | A modal spell or permanent has the chosen face only | `gx-view::chars` `CHARS_BASE` read | `view` | follows; gx follows (1 scn): `scenarios/712/a-modal-card-is-cast-as-either-face.scn` |
| 712.7 | Only double-faced tokens and cards can transform or convert | `gx-core::exec` `SetFace` (transform) check (701.27d, 701.28d) | `op` | deviates: any two-face card transforms; gx follows (1 scn) |
| 712.8 | A double-faced spell is cast front face up by default | `gx-core::control::cast` | `frame` | follows; gx partial (712.8 partial) |
| 712.8a | Cast transformed or converted: back face up on the stack | `gx-core::control::cast` `cast_as` transformed | `frame` | follows; gx follows |
| 712.8b | A modal card's face is chosen before casting | `gx-core::control::cast` 601.2a; a cast during a resolution (608.2g) asks it in `gx-core::exec::sets::cast` (`scenarios/608/a-modal-card-cast-by-a-resolving-effect-may-be-cast-as-its-back-face.scn`) | `frame` | follows; gx follows |
| 712.8c | Only that face is checked and goes on the stack | `gx-core::control::cast::castable` `castable_card` per face option (`cast/faces.rs` `options`) | `view` | follows; gx follows (1 scn): `scenarios/712/a-modal-card-is-cast-as-either-face.scn` |
| 712.8d | A front-face ability that allows a transformed cast is read when checking | `gx-view::cast_cand` reads the front row's permission | `view` | follows; gx not-impl: no scenario cites it |
| 712.9 | Playing a modal card as a land: choose a land face | `gx-core::control::land` lists `PLAY_BACK` for a modal card's land back face; the `ZoneMove`'s `b` names the face it enters with | `frame` | follows; gx follows |
| 712.10 | A resolving double-faced spell enters with the same face up | `gx-core::control::resolve` | `frame` | follows; gx follows (1 scn): `scenarios/712/a-double-faced-card-shows-its-front-face.scn` |
| 712.11 | From another zone: front face up by default | `gx-state::zone` `ZoneMove` | `event` | partial |
| 712.11a | Put onto the battlefield transformed: back face up, if it is a double-faced card | `gx-state::emit` `ZoneMove` `b` (`enter_face::TRANSFORMED`) sets the face and the transformed status | `event` | partial: `PUT_ONTO_BATTLEFIELD` handles the transformed/converted flag, but the 712.7 check for other ops is not built |
| 712.11b | Told to enter with an instant or sorcery face up: it stays where it is, or goes to the graveyard from the stack (widened from the modal-only rule) | `gx-state::zone` `ZoneMove` check on the face it would enter with | `event` | follows: `gx-core::exec::library` `PUT_ONTO_BATTLEFIELD` keeps a card with an instant or sorcery back face where it is, or sends it from the stack to its owner's graveyard; gx follows |
| 712.12 | Cast or put face down: no face up; profile applies | `gx-view::chars` layer 1b | `view` | partial |
| 712.12a | A face-down double-faced permanent cannot transform; turned up, front face up | `gx-core::exec` `SetFace` (transform) check; `TurnFaceUp` sets the front | `op` | follows; gx follows |
| 712.13 | Double-faced permanents cannot be turned face down | `gx-core::exec` `TurnFaceDown` check | `op` | deviates: can be turned face down; gx not-impl: no scenario cites it |
| 712.14 | Exiled face down: stays hidden | `gx-view::seat_view` | `view` | n/a: physical |
| 712.15 | Transforming or converting is not a new object; effects continue | `gx-state::event` `SetFace` (transform) keeps the incarnation | `event` | follows; gx follows (1 scn): `scenarios/701/transform-turns-the-same-object-over.scn` |
| 712.16 | Name choices: either face's name, not both | `gx-core::control::choose` name choice (`choose::kind::NAME`, `Program::choosable_names`, `Program::name_count`) | `decision` | follows; gx follows |
| 713 | Group title (new at the 2026-11-06 pin) | none | `definition` | none |
| 713.1 | Meld cards: a face and half an oversized face; not double-faced cards | `gx-compile::layout` meld layout, `meld_partner` | `compile` | follows; gx unbuilt (#90) |
| 713.1a | Melding exiles both and puts them onto the battlefield as one | `gx-core::exec` `MELD` op, `Meld` event, pile record | `op` | follows; gx unbuilt (#90) |
| 713.1b | Meld back faces matter only for the melded permanent | `gx-compile::layout` melded row used only by a pile | `compile` | follows; gx unbuilt (#90) |
| 713.1c | Meld cards cannot transform or convert | `gx-core::exec` `SetFace` (transform) check | `op` | deviates: meld card can transform; gx unbuilt (#90) |
| 713.2, 713.2a-713.2g | The meld pairs | `gx-compile::layout` meld pair table from the IR | `table` | follows; gx unbuilt (#90) |
| 713.3 | Anyone allowed to look at a meld card may see both sides | `gx-view::seat_view` | `view` | n/a: physical |
| 713.4 | Meld cards in hidden zones must look like other cards | `gx-view::seat_view` hidden objects carry no face data | `view` | n/a: physical |
| 713.5 | A meld front and the combined back each have their own characteristics | `gx-compile::layout` front row and melded row | `compile` | follows; gx unbuilt (#90) |
| 713.5a | Off the battlefield (stack included): front face only | `gx-view::chars` `CHARS_BASE` read | `view` | follows; gx unbuilt (#90) |
| 713.5b | On the battlefield front face up: front face only | `gx-view::chars` `CHARS_BASE` read | `view` | follows; gx unbuilt (#90) |
| 713.5c | A melded permanent has only the melded face | `gx-view::chars` `CHARS_BASE` read from the pile | `view` | follows; gx unbuilt (#90) |
| 713.6 | Melded cards enter as one permanent, back faces up | `gx-core::exec` `MELD` op | `op` | follows; gx unbuilt (#90) |
| 713.7 | Meld cards on the battlefield cannot be turned face down | `gx-core::exec` `TurnFaceDown` check | `op` | deviates: can be turned face down; gx unbuilt (#90) |
| 713.8 | A melded permanent leaving: one permanent leaves, two cards arrive | `gx-state::zone` `ZoneMove` of a pile | `event` | follows; gx unbuilt (#90) |
| 713.8a | Owner orders the cards in graveyard or library | `gx-core::control::choose` order decision | `decision` | partial: fixed order; gx unbuilt (#90) |
| 713.8b | Exiling player orders their stamps | `gx-core::control::choose` stamp order | `decision` | partial: fixed order; gx unbuilt (#90) |
| 713.8c | Effects that find the new object find both cards | `COLLECT_NEXT` ahead of the exile takes every card it makes into the set the return record holds (`gx-compile::routine::until`, `gx-core::exec::delay`) | `event` | partial: a moved set, and an exile that returns at the next end step, when its source leaves or by a delayed trigger; one object's register follows one card; gx follows for these: scenario a-real-exile-until-the-next-end-step-returns-both-cards-of-a-melded-permanent |
| 713.8d | Replacements on the melded permanent's move apply to all | `gx-core::replace` once for the pile | `index` | follows; gx unbuilt (#90) |
| 713.8e | It counts as one object moving | `gx-core::exec::sets` `COUNT_SET` #1 and the loops over what moved ask which card stands for its permanent (`prop::LEADS`) | `op` | unknown: not located; gx follows (2 scn): `scenarios/713/a-real-sweeper-counts-a-melded-permanent-as-one-creature-destroyed.scn`, engine point `merged-permanent-moves-as-many`; gx partial: permanents returned to a hidden zone are counted by their cards, and a trigger for "a card" put into a zone sees one card of the permanent |
| 713.9 | Name choices may name the combined back face | `gx-core::control::choose` name choice offers the melded row's name | `decision` | follows; gx unbuilt (#90) |
| 714 | Group title | none | `definition` | none |
| 714.1, 714.2, 714.2a-714.2c | Substitute cards and what they show; the write-in style now stands for any double-faced or meld card | none: a physical stand-in; the object is the card | `definition` | n/a: physical |
| 714.3 | The represented card is set aside before the game | none: a physical stand-in | `definition` | n/a: physical |
| 714.4 | The substitute is the card it represents | none: the engine holds the real card, never a substitute, so the equivalence needs no code; `seat_view` already shows the card | `definition` | n/a: physical |
| 714.5 | In a public zone, swap in the real card | none: a physical stand-in; `seat_view` already shows the card | `definition` | n/a: physical |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Object.FaceIdx`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L820) | follows 35 of 59, partial 7, deviates 4, unknown 1 | A face index on the object; the transform walk has no meld, face-down or instant-face gate; double-faced permanents can be turned face down; meld followers track only one card. |
| Forge | [`getFaceupCardStateName`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4313) | not established | The back side's state is chosen from the card's split type when the card is on its back side. Transform gates were not read. |
| XMage | [`PermanentImpl.transformed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L73) | not established | A transformed flag on the permanent picks the main card or the second face. |
| phase.rs | [`GameObject.transformed`, `back_face`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L745) | not established | Boolean plus back-face data on the object. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 8 rows</summary>

| Scenario | Proves |
|---|---|
| Transform a creature back face up; its mana value is the front's | 712.6d |
| A transformed permanent is bounced and is cast again: front face | 712.6a |
| Try to transform a melded permanent and a face-down double-faced permanent | 713.1c, 712.12a |
| Try to turn a double-faced permanent or a melded permanent face down: nothing | 712.13, 713.7 |
| Melded permanent exiled by an "exile, then return" effect: both cards return | 713.8c |
| Opponent's seat view of a modal double-faced card in hand shows a card back | 712.5 |
| Put a modal double-faced card with a sorcery front onto the battlefield from the stack: it goes to the graveyard | 712.11b |
| Play a modal double-faced card as a land, front or back face | 712.9 |

</details>
