# CR 708 Face-Down Spells and Permanents

Face-down is face state: a profile id in the object's `down` byte selects a
program face-down profile, applied in layer 1b. Turning face up or down is an
event that keeps the object and restamps it. What each seat may see of a
face-down object is `gx-view::seat_view`. Mechanism:
[copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 708 | Group title | none | `definition` | none |
| 708.1 | Some cards allow face-down spells and permanents | `gx-prog::table` face-down profiles | `table` | follows; gx partial (708.1 partial) |
| 708.2 | A face-down object has only the characteristics its profile lists | `gx-view::chars` layer 1b | `view` | follows; gx partial (708.2 partial) |
| 708.2a | Turned face down with no profile stated: plain 2/2 nameless creature | `gx-prog::table` plain profile | `table` | follows; gx follows |
| 708.2b | A face-down permanent cannot be turned face down again | `gx-core::exec` `TurnFaceDown` check | `op` | follows; gx not-impl: no scenario cites it |
| 708.3 | Put onto the battlefield face down: turned face down first, so no enters abilities of the card apply | `gx-state::zone` `ZoneMove` sets `down` before entry replacements and triggers | `event` | follows; gx follows |
| 708.4 | Cast face down: turned face down before it is put on the stack | `gx-core::control::cast` lists the cast (`cast_as::FACE_DOWN`) and prices it {3}; `PushSpell`'s fold sets `down`; keyword lowers and compiles (#1073a); the face-down cast is #1073b; real cards cast it only once `RealBook` serves the fact (owner question) | `frame` | partial |
| 708.5 | You may look at your own face-down spells and permanents | `gx-view::seat_view` controller sees the face; a permission to look at others' face-down creatures is a `SHOWN` player rule with `FACE_DOWN` (`top_permit::look`) | `view` | follows; gx follows |
| 708.6 | Face-down objects must be distinguishable | `gx-view::seat_view` stable per-object identity in the seat view | `view` | n/a: object ids distinguish |
| 708.7 | Turning face up when the rules allow; spells usually cannot be turned up | `gx-core::control::special` (`turn_face_up`, `list_with_lands`): the turn-face-up special action (116.2b) per profile | `frame` | partial: only morph-like |
| 708.8 | Turned face up: copiable values revert; same object; no enters | `gx-state::event` `TurnFaceUp` clears `down`, restamps (613.7f); "when this creature is turned face up" is an `On::TurnedFaceUp` row heard on `TurnFaceUp`, producer `gx-front::lower::lanes::sb_trig` and `gx-compile::layout::targeting` (`scenarios/708/a-real-card-triggers-when-it-is-turned-face-up.scn`) | `event` | follows; gx follows |
| 708.9 | Face-down objects leaving the battlefield, or the stack, are revealed; so are all that are left as the game ends or their owner leaves it | `gx-state::event::emit::faces`: the `ZoneMove` and `GameOver` folds | `event` | follows: spell case unverified; gx follows |
| 708.10 | A face-down permanent that becomes a copy stays face down with copied values | `gx-view::chars` 1a then 1b (`chars::copy::apply` keeps a face-down member's profile); mutant `FaceDownCopyShowsCopiedValues` (`rules_r6`) | `view` | follows; gx partial: the copy producer is real (gx-front `lower/lanes/core_copy.rs`, gx-compile `layout/copy.rs`; scenario a-face-down-permanent-that-becomes-a-copy-stays-face-down covers the first two sentences), but no real card is put face down in play (the morph face-down cast and turn-up of a real row are not wired to `face_down_cast`), so the turned-up sentence is unproven |
| 708.11 | "As this is turned face up" applies as it turns | `gx-core::replace` turn-face-up replacement | `index` | follows; gx follows (4 scn) |
| 708.12 | Revealing a face-down permanent uses its face-up characteristics | `gx-core::exec` reveal reads the `CHARS_BASE` face without layer 1b | `op` | unknown: not located; gx follows (a-face-down-permanent-is-revealed-as-it-leaves) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Object` face-down state](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L842) | follows 10 of 15, partial 2, unknown 1, n/a 1 | Later layers still reach a face-down permanent; manifested and cloaked cards cannot turn face up by every path (708.7). |
| Forge | [`Card.turnFaceUp`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L867), [`updateCloneState`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4304) | 708.10 correct | When the card is face down its face-down state is shown whatever clone states exist, so a copy does not reveal it. |
| XMage | [`BecomesFaceDownCreatureEffect`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/abilities/effects/common/continuous/BecomesFaceDownCreatureEffect.java#L103) | 708.2 correct | The face-down profile is a layer 1b effect, after copy effects in 1a. |
| phase.rs | [`derive_layer_characteristics`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/layers.rs#L3714) | 708.2 correct | Face-down battlefield objects are collected during the reset and their profile is reapplied after layer 1a. |

## Scenarios

<details>
<summary>Full numbers: scenarios, 6 rows</summary>

| Scenario | Proves |
|---|---|
| Manifest a creature card with an enters trigger: no trigger | 708.3 |
| Turn a morph face up with a pump on it: pump stays, no enters trigger | 708.8 |
| Face-down creature dies: revealed to all | 708.9 |
| Opponent's seat view shows two face-down creatures as distinct unknown objects | 708.5, 708.6 |
| A card exiled face down, moved to the battlefield face up: its own entry applies | 614.12, 708.2 |
| A face-down creature turns up at any priority, with an empty stack and with a spell on the stack | 708.7, 116.2b |

</details>
