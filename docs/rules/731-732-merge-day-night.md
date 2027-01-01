# CR 731 to 732 Merging with Permanents and Day and Night

A merged permanent is one object plus a pile record of its components in the
`PILE` facet, written by `SetFace` with the merge code (D5); the `chars` walk
takes its `CHARS_BASE` input from the top component, and leaving the
battlefield moves every component. Day and night is a game designation in the
`DESIGNATION` facet, changed by `SetFace{day-night}` from a turn-based check in the
untap step that reads the previous turn's `CAST_TALLY`. Mechanism:
[copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 731 | Group title | none | `definition` | none |
| 731.1 | One keyword merges objects (mutate, 702.140) | `gx-compile::keyword` mutate expansion | `compile` | follows; gx partial: the merge of 702.140c (`control::resolve::mutate`) |
| 731.2 | Merging places the object over or under the permanent | `gx-state::event` `SetFace` (merge) writes the pile | `event` | follows; gx follows (2 scn): `scenarios/702/a-real-merged-creature-that-died-triggers-the-card-that-was-under-its-top.scn`; `SetFace` (merge) writes the pile (`event::emit::pile`) |
| 731.2a | Only the top component's characteristics, unless stated | `gx-view::chars` `CHARS_BASE` input from the pile top | `view` | follows; gx follows (5 scn): `scenarios/613/a-real-card-merged-over-a-clone-has-the-abilities-of-what-it-copies.scn`; the top's face, and the abilities of every component (`chars::pile_faces`) |
| 731.2b | The merging object leaves its zone; the permanent is the same object | `gx-state::event` `SetFace` (merge): the spell's slot ends, the permanent keeps its ObjRef | `event` | follows; gx follows (1 scn): `scenarios/731/a-real-exile-until-the-next-end-step-returns-all-three-cards-of-a-merged-permanent.scn`; the merge keeps the ObjRef |
| 731.2c | Not a new permanent: no new control, effects keep applying | `gx-state::event` `SetFace` (merge) keeps the object and its control | `event` | follows; gx partial: the merge leaves control and sickness alone; `TIMESTAMP` is the merge's (731.2a, 613.7a) |
| 731.2d | A token only if the top is a token | `gx-view::chars` token bit from the pile top | `view` | follows; gx follows (1 scn): `scenarios/731/a-token-of-a-merged-permanent-does-not-come-back-with-the-card-that-was-on-it.scn`; the merge sets the token bit from the top |
| 731.2e | Face-up or face-down status from the top component | `gx-view::chars` layer 1b from the pile top | `view` | unknown; gx follows (2 scn): `scenarios/731/a-real-card-merged-over-a-face-down-creature-turns-it-face-up.scn`; a face-up card on top turns the permanent face up, engine point `merged-over-stays-face-down` |
| 731.2f | Turning a merged permanent face down or up turns every component | `gx-state::event` `TurnFaceDown`, `TurnFaceUp` over the pile | `event` | not-impl; gx follows (1 scn): `scenarios/731/a-real-face-down-creature-with-a-card-merged-under-it-turns-face-up-with-both.scn`; `TurnFaceUp` turns every component |
| 731.2g | A face-down merged permanent with an instant or sorcery cannot turn up; it is revealed | `gx-core::exec` `TurnFaceUp` check | `op` | not-impl; gx unbuilt (#2377): no merge path in `gx-core` or `gx-state` |
| 731.2h | Flip-card components use their flipped values | `gx-view::chars` `CHARS_BASE` input per component | `view` | not-impl; gx follows (1 scn): `scenarios/731/a-real-flip-card-under-a-merged-card-flips-and-gives-its-other-abilities.scn` |
| 731.2i | A merged permanent is not double-faced; it cannot transform | `gx-core::exec` `SetFace` (transform) check | `op` | not-impl; gx follows (3 scn): `scenarios/702/a-real-nightbound-card-under-a-merged-card-turns-over-as-day-comes.scn`; `SetFace` (transform) turns the double-faced components, engine point `only-the-top-part-turns` |
| 731.2j | A face-up merged permanent with a double-faced component cannot be turned face down | `gx-core::exec` `TurnFaceDown` check | `op` | not-impl; gx unbuilt (#2377): no merge path in `gx-core` or `gx-state` |
| 731.3 | Leaving: one permanent leaves, each component goes to the zone | `gx-state::zone` `ZoneMove` of a pile | `event` | follows; gx follows (7 scn): `scenarios/702/a-real-merged-creature-given-up-for-mana-leaves-with-both-cards.scn`; `ZoneMove` of a pile moves every card |
| 731.3a | Owner orders the new objects in graveyard or library | `gx-core::control::choose` order decision | `decision` | partial: no choice; gx follows (2 scn): `scenarios/731/a-real-merged-permanent-put-on-top-of-the-library-goes-there-in-its-owners-order.scn`; the owner orders cards put into a library (`control::replace::tucked`); a graveyard keeps the order of the pile |
| 731.3b | Exiling player orders their stamps | `gx-core::control::choose` stamp order | `decision` | partial: no choice; gx partial: exiled cards keep the order of the pile, nobody is asked |
| 731.3c | Effects that find the new object find all of them | `gx-state::zone` move returns every new ObjRef | `event` | unknown; gx follows (5 scn): `scenarios/731/a-real-exile-until-the-next-end-step-returns-all-three-cards-of-a-merged-permanent.scn`; what finds the new object finds them all, engine point `merged-cards-found-two-at-most` |
| 731.3d | Replacements on the move apply to all components | `gx-core::replace` once for the pile | `index` | partial; gx follows: one `ZoneMove` for the pile is replaced once |
| 731.3e | "Card" replacements apply to card components only | `gx-core::replace` per component card or token | `index` | partial; gx follows (2 scn): `scenarios/731/a-real-effect-exiles-the-card-under-a-merged-token-in-place-of-the-graveyard.scn`; a token's cards have a destination of their own, engine point `card-under-a-token-not-replaced` |
| 732 | Group title | none | `definition` | none |
| 732.1 | Day and night are game designations; the game starts with neither | `gx-state::store` game `DESIGNATION` (day or night) | `table` | follows; gx follows (made-up spell: no real card is needed; scenario `neither-day-nor-night-is-left-alone-by-the-untap-step`, engine point `neither-turns-night`); the designation is the header byte `day_night`, set by `SetFace{day-night}`, which the effects "it becomes day" and "it becomes night" propose (`DESIGNATE seat, DESIGNATE_DAY_NIGHT, v`), and which a trigger for day becoming night or night becoming day hears when it changes from one to the other, never from neither (scenarios `a-real-night-spell-hears-the-day-night-trigger`, `a-real-creature-entering-a-game-with-neither-hears-no-change`, `a-real-night-condition-shrinks-a-creature-more`; engine point `day-night-hears-the-first`) |
| 732.1a | "Day becomes night" means losing one and gaining the other | `gx-state::event` `SetFace{day-night}` | `event` | follows; gx follows (scenario `day-becomes-night-when-the-previous-active-seat-cast-no-spell`, engine point `night-written-as-day`) |
| 732.2 | Checked as the second part of the untap step | `gx-core::control::step` untap turn-based action (502.2) | `frame` | follows; gx follows (scenario `night-becomes-day-when-the-previous-active-seat-cast-two-spells`, engine point `night-ignores-previous-turn`); `TurnBegin` keeps the spells the turn's active seat cast in `spells_prev_active`, the untap step reads it |
| 732.2a | Day to night when the previous active player cast no spells | `gx-core::control::step` reads the previous turn's `CAST_TALLY` | `frame` | follows; gx follows (scenario `day-stays-day-when-the-previous-active-seat-cast-one-spell`, engine point `day-turns-at-one-spell`) |
| 732.2b | Night to day when the previous active player cast two or more | `gx-core::control::step` | `frame` | follows; gx follows (scenarios `night-becomes-day-when-the-previous-active-seat-cast-two-spells` and `night-stays-night-when-two-seats-cast-one-spell-each`, engine point `night-ignores-previous-turn`) |
| 732.2c | Neither: no check | `gx-core::control::step` | `frame` | follows; gx follows (same scenario as 732.1, engine point `neither-turns-night`) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`Object.MergedCards`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/state/object.go#L892) | 731: follows 7 of 19, not-impl 5; 732: follows 6 of 7 | The cards under the top card are held on the object; face-down, flip and double-faced components are not handled; no ordering choice on leaving. |
| Forge | [`Card.addCloneState` from mutate](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L1492) | not established | Mutating adds a clone state at the mutate timestamp; the pile itself was not read. |
| XMage | not read | not established | |
| phase.rs | [`GameObject.merged_components`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L1263) | not established | A list of component ids on the object. |

## Scenarios

| Scenario | Proves |
|---|---|
| Mutate onto a pumped creature: pump stays, no summoning sickness change | 731.2c |
| Mutated pile dies: every component in the graveyard, in the chosen order | 731.3, 731.3a |
| Mutate a nontoken under a token: the result is a token | 731.2d |
| No spells cast by the active player on a day turn: night next untap | 732.2a |
| Two spells cast on a night turn: day next untap | 732.2b |
