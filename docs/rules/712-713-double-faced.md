# CR 712 to 713 Double-Faced Cards and Substitute Cards

A double-faced card is a face table with a front and a back row (or, for meld
cards, a front row and a share of a melded row); which face is up is the
object's face index, changed only by `SetFace` (transform), `SetFace` (convert) and `Meld` events
whose checks enforce 712.4c, 712.9, 712.10, 712.15a and 712.16. Hidden-zone
sameness (712.7) and substitute cards (713) are `gx-view::seat_view`: a seat
never learns more than a card back. Mechanism:
[copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

## Rule map

| CR | Subject | Home | Mechanism | gorge |
|---|---|---|---|---|
| 712 | Group title | none | `definition` | none |
| 712.1 | A double-faced card has a face on each side, or half an oversized face | `gx-compile::layout` dfc, mdfc, meld layouts | `compile` | n/a: definitional |
| 712.2, 712.2a-712.2c | Transforming double-faced cards and their face symbols | `gx-compile::layout` dfc layout; symbols are print only | `definition` | n/a: definitional |
| 712.3, 712.3a-712.3c | Modal double-faced cards and their symbols and hint bars | `gx-compile::layout` mdfc layout; symbols are print only | `definition` | n/a: definitional |
| 712.4 | Meld cards | `gx-compile::layout` meld layout, `meld_partner` | `compile` | follows |
| 712.4a | Melding exiles both and puts them onto the battlefield as one | `gx-core::exec` `MELD` op, `Meld` event, pile record | `op` | follows |
| 712.4b | Meld back faces matter only for the melded permanent | `gx-compile::layout` melded row used only by a pile | `compile` | follows |
| 712.4c | Meld cards cannot transform or convert | `gx-core::exec` `SetFace` (transform) check | `op` | deviates: meld card can transform |
| 712.5, 712.5a-712.5g | The meld pairs | `gx-compile::layout` meld pair table from the IR | `table` | follows |
| 712.6 | Anyone allowed to look at the card may see both faces | `gx-view::seat_view` | `view` | n/a: physical |
| 712.7 | Double-faced cards in hidden zones must look like other cards | `gx-view::seat_view` hidden objects carry no face data | `view` | n/a: physical |
| 712.8 | Each non-meld face has its own characteristics; meld fronts and the melded face likewise | `gx-compile::layout` one row per face | `compile` | follows |
| 712.8a | Outside the battlefield and stack: front face only | `gx-state::zone` `ZoneMove` resets the face index | `event` | partial: back-face spell leaving the stack keeps its face |
| 712.8b | A meld card on the stack: front face | `gx-view::chars` `CHARS_BASE` read | `view` | follows |
| 712.8c | A transforming spell is front face up on the stack unless cast transformed | `gx-view::chars` `CHARS_BASE` read reads the face index | `view` | follows |
| 712.8d | A permanent front face up has only front characteristics | `gx-view::chars` `CHARS_BASE` read | `view` | follows |
| 712.8e | Back face up: back characteristics; mana value from the front | `gx-view::chars` `CHARS_BASE` read back row with the front's cost for mana value | `view` | follows |
| 712.8f | A modal spell or permanent has the chosen face only | `gx-view::chars` `CHARS_BASE` read | `view` | follows |
| 712.8g | A melded permanent has only the melded face | `gx-view::chars` `CHARS_BASE` read from the pile | `view` | follows |
| 712.9 | Only double-faced permanents (not meld) can transform or convert | `gx-core::exec` `SetFace` (transform) check | `op` | deviates: any two-face card transforms |
| 712.10 | Transforming into an instant or sorcery face does nothing | `gx-core::exec` `SetFace` (transform) check | `op` | deviates |
| 712.11 | A double-faced spell is cast front face up by default | `gx-core::control::cast` | `frame` | follows |
| 712.11a | Cast transformed or converted: back face up on the stack | `gx-core::control::cast` `cast_as` transformed | `frame` | follows |
| 712.11b | A modal card's face is chosen before casting | `gx-core::control::cast` 601.2a | `frame` | follows |
| 712.11c | Only that face is checked and goes on the stack | `gx-view::cast_cand` per face | `view` | follows |
| 712.11d | A front-face ability that allows a transformed cast is read when checking | `gx-view::cast_cand` reads the front row's permission | `view` | follows |
| 712.12 | Playing a modal card as a land: choose a land face | `gx-core::control::priority` play-land action per face | `frame` | follows |
| 712.13 | A resolving double-faced spell enters with the same face up | `gx-core::control::resolve` | `frame` | follows |
| 712.13a | Effects that make a front-up spell enter transformed | `gx-core::replace` enters-transformed replacement | `index` | unknown: not located |
| 712.14 | From another zone: front face up by default | `gx-state::zone` `ZoneMove` | `event` | partial |
| 712.14a | Put onto the battlefield transformed: back face up, if it is a double-faced card | `gx-state::zone` with the 712.9 check | `event` | partial: non-double-faced still enters |
| 712.14b | A modal card whose front is not a permanent stays put | `gx-state::zone` `ZoneMove` check | `event` | unknown: not located |
| 712.14c | Melded cards enter as one permanent, back faces up | `gx-core::exec` `MELD` op | `op` | follows |
| 712.15 | Cast or put face down: no face up; profile applies | `gx-view::chars` layer 1b | `view` | partial |
| 712.15a | A face-down double-faced permanent cannot transform; turned up, front face up | `gx-core::exec` `SetFace` (transform) check; `TurnFaceUp` sets the front | `op` | partial: transform not blocked |
| 712.16 | Double-faced and melded permanents cannot be turned face down | `gx-core::exec` `TurnFaceDown` check | `op` | deviates: can be turned face down |
| 712.17 | Exiled face down: stays hidden | `gx-view::seat_view` | `view` | n/a: physical |
| 712.18 | Transforming is not a new object; effects continue | `gx-state::event` `SetFace` (transform) keeps the incarnation | `event` | follows |
| 712.19 | Name choices: either face's name, not both | `gx-core::control::choose` name choice | `decision` | follows |
| 712.20 | "As this transforms" applies as it transforms | `gx-core::replace` transform replacement | `index` | follows |
| 712.21 | A melded permanent leaving: one permanent leaves, two cards arrive | `gx-state::zone` `ZoneMove` of a pile | `event` | follows |
| 712.21a | Owner orders the cards in graveyard or library | `gx-core::control::choose` order decision | `decision` | partial: fixed order |
| 712.21b | Exiling player orders their stamps | `gx-core::control::choose` stamp order | `decision` | partial: fixed order |
| 712.21c | Effects that find the new object find both cards | `gx-state::zone` move returns every new ObjRef | `event` | deviates: follows only one |
| 712.21d | Replacements on the melded permanent's move apply to all | `gx-core::replace` once for the pile | `index` | follows |
| 712.21e | It counts as one object moving | `gx-core::trigger` event batch counts the pile once | `index` | unknown: not located |
| 713 | Group title | none | `definition` | none |
| 713.1, 713.2, 713.2a-713.2c | Substitute cards and what they show | none: a physical stand-in; the object is the card | `definition` | n/a: physical |
| 713.3 | The represented card is set aside before the game | none: a physical stand-in | `definition` | n/a: physical |
| 713.4 | The substitute is the card it represents | none: the engine holds the real card, never a substitute, so the equivalence needs no code; `seat_view` already shows the card | `definition` | n/a: physical |
| 713.5 | In a public zone, swap in the real card | none: a physical stand-in; `seat_view` already shows the card | `definition` | n/a: physical |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Object.FaceIdx`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L820) | follows 31 of 59, deviates 5 | A face index on the object; the transform walk has no meld, face-down or instant-face gate; double-faced permanents can be turned face down; meld followers track only one card. |
| Forge | [`getFaceupCardStateName`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4313) | not established | The back side's state is chosen from the card's split type when the card is on its back side. Transform gates were not read. |
| XMage | [`PermanentImpl.transformed`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/permanent/PermanentImpl.java#L73) | not established | A transformed flag on the permanent picks the main card or the second face. |
| phase.rs | [`GameObject.transformed`, `back_face`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L745) | not established | Boolean plus back-face data on the object. |

## Scenarios

| Scenario | Proves |
|---|---|
| Transform a creature back face up; its mana value is the front's | 712.8e |
| A transformed permanent is bounced and is cast again: front face | 712.8a |
| Try to transform a melded permanent and a face-down double-faced permanent | 712.4c, 712.15a |
| Try to turn a double-faced permanent face down: nothing | 712.16 |
| Melded permanent exiled by an "exile, then return" effect: both cards return | 712.21c |
| Opponent's seat view of a modal double-faced card in hand shows a card back | 712.7 |
