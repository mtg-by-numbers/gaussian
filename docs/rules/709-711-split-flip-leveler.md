# CR 709 to 711 Split Cards, Flip Cards and Leveler Cards

Split, Room and flip cards are rows of the face table with a layout tag; which
row is up is face state, and the `chars` walk reads it from `CHARS_BASE`. Room doors and leveler bands are
keyword expansions: door designations gate statics, level bands are statics
conditioned on level counters. Mechanism:
[copies, faces and merged permanents](../hld/11-copy-faces.md). Terms:
[glossary](../glossary.md).

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 709 | Group title | none | `definition` | none |
| 709.1, 709.2 | Two faces on one card; it is one card | `gx-compile::layout` split layout, left and right rows; `gx-core::control::cast::faces` lists both halves of the one card; the `DRAW` op draws it as one card; scenarios `a-split-card-is-one-card-with-two-castable-halves` and `a-split-card-drawn-is-one-card`, engine points `SplitListsOneHalf` and `SplitDrawCountsTwo` | `compile` | follows; gx follows (1 scn each) |
| 709.3 | Choose the half before casting | `gx-core::control::cast` 601.2a half choice; a cast during a resolution (608.2g) asks the half in `gx-core::exec::sets::cast` over the same `cast::face_options` table (`scenarios/608/a-split-card-cast-by-a-resolving-effect-is-cast-as-the-half-its-controller-picks.scn`) | `frame` | follows; gx partial (709.3 partial) |
| 709.3a | Only the chosen half is checked for castability and goes on the stack | `gx-view::cast_cand` per-half candidates; a cast during a resolution tests a mana-value cap and the targets per half (`gx-core::exec::sets::cast`, `gx-core::control::resolve::begin_cast`; `scenarios/608/a-mana-value-cap-is-tested-against-the-half-being-cast.scn`, `scenarios/608/a-half-with-no-legal-target-is-not-offered-to-a-resolving-cast.scn`) | `view` | follows; gx follows |
| 709.3b | On the stack only the cast half exists | `gx-view::chars` `CHARS_BASE` read reads `cast_as` half | `view` | follows; gx partial (709.3b partial) |
| 709.3c | A cast copy of a split card keeps both halves separately | `gx-core::exec` copy keeps the card | `op` | follows; gx unbuilt: no effect casts a copy of a card (707.12) |
| 709.4 | Outside the stack, both halves combined | `gx-view::chars` `CHARS_BASE` read combined row | `view` | follows; gx partial (709.4 partial) |
| 709.4a | A split card has two names; either can be chosen | `gx-core::control::choose` name choice lists both (`choose::kind::NAME`, `Program::choosable_names`, `Program::name_count`) | `decision` | follows; gx follows |
| 709.4b | Combined mana cost; colours and mana value from it | `gx-front::lower::split::combine` sums the halves' costs into face 0; `gx-compile::layout::compile_card` compiles it as the combined row (cost, colours, mana value) | `compile` | partial: off-stack abilities unverified |
| 709.4c | Every card type and ability of both halves | `gx-front::lower::split::combine`: face 0 has both halves' types and their non-spell abilities; `gx-compile::layout::compile_card` combined row; scenario `a-split-card-has-the-types-of-both-halves`, mutant `SplitTypesLeftOnly` | `compile` | partial |
| 709.4d | A fused split spell has both halves combined | `gx-view::chars` `CHARS_BASE` read, `cast_as` fused | `view` | follows; gx partial (709.4d partial) |
| 709.5 | Shared type line: two statics, one per half | `gx-front::lower::faces` lowers a split card of two Room enchantments as `Layout::Room` (face 0 the halves combined, faces 1 and 2 the halves); `gx-compile::layout::compile_card` adds face 3, the shared type line (types and subtypes, no cost, no text); `gx-core::act::entering::room` puts a Room that enters with no half cast onto face 3; scenario `a-real-room-that-enters-uncast-has-only-its-shared-type-line`, engine point `room-uncast-shows-halves` | `compile` | follows; gx follows for the permanent; a Room spell copy is unverified |
| 709.5a | Each half has the shared types | `gx-compile::layout::faces` `room_shared`: face 3 has the types, supertypes and subtypes both halves have, and every real Room lowers with halves that agree on them (`gx-front::lower::split::is_room`); scenario `a-real-room-that-enters-uncast-has-only-its-shared-type-line`, wrong compile `room-shared-line-types-dropped` | `compile` | follows; gx follows |
| 709.5b | Each half's existence is copiable, even on the stack | `gx-core::exec::faces` `room_copy`: a token copy of a Room names face 3 whatever doors the Room has unlocked, so the copy has both halves and no door unlocked; scenario `a-copy-of-a-real-room-has-both-halves-and-no-door-unlocked`, engine point `room-copy-keeps-doors`; a clone that enters as a copy mends the copied value the same way (`gx-core::act::entering::copying`; scenario `a-clone-of-a-room-with-a-door-open-has-no-door-unlocked`), and a copy of a Room spell keeps the half it was cast as, so its token enters with that door open (scenario `a-copy-of-a-room-spell-cast-as-a-half-enters-with-that-door-unlocked`, engine point `room-spell-copy-enters-locked`); a permanent that is a copy of a Room (clone or `COPY_VALUE`) has the Room's halves: the unlock action, `SET_FACE` and the door triggers read the copiable values' card (`door::card_of`), `chars` layer 1a shows the half its own door bits name, and `COPY_VALUE` mends the value like the entering copy; scenarios `a-clone-of-a-room-is-offered-its-doors-and-shows-the-half-unlocked` and `a-permanent-that-becomes-a-copy-of-a-room-has-its-halves-and-no-door`, engine points `room-copy-reads-own-card`, `room-copy-shows-no-door`, `room-copy-trigger-reads-own-card` | `view` | follows; gx follows |
| 709.5c | Left and right unlocked are designations | `gx-state::event::emit::faces` `SetFace` change `UNLOCK` (door `c`) writes the facts-word bit `DOOR_0` or `DOOR_1` and the face shown (left alone face 1, right alone face 2, both face 0); `gx-core::exec::faces` offers it for a locked door of a `ROOM` layout; scenario `an-unlocked-door-is-a-designation-the-room-shows`, engine point `unlock-writes-no-designation`; a Room with neither door shows its shared type line (709.5) | `table` | follows; gx follows |
| 709.5d | A cast half enters unlocked | `gx-state::event::emit::faces` `face_carry` sets the door bit of the half a resolving spell was cast as; the cast offers both halves of a `ROOM` layout (`gx-core::control::cast::faces`); scenario `a-room-enters-with-the-door-of-the-half-cast-unlocked`, engine point `cast-half-enters-locked`; a Room that enters uncast has neither door and shows its shared type line (709.5) | `event` | follows; gx follows |
| 709.5e | Paying a locked half's cost unlocks it, sorcery speed | `gx-core::control::special::room`: the half's mana cost through a cost-only frame, then `SET_FACE` `UNLOCK`; scenario `a-locked-half-is-unlocked-by-paying-its-cost-as-a-special-action`, engine points `unlock-cost-unpaid`, `unlock-offered-when-unlocked` | `frame` | follows; gx follows; a phased-out or face-down Room is offered nothing (scenario `a-phased-out-or-face-down-room-offers-no-door-to-unlock`, engine points `unlock-offered-phased-out`, `unlock-offered-face-down`) |
| 709.5f, 709.5g | Effects that unlock or lock a half | `gx-front::lower::lanes::door_effect` lowers the keyword actions to `Effect::UnlockDoor` and `Effect::LockOrUnlockDoor` of the source or a target; `gx-compile::routine::door` emits `SET_FACE <o>, #5 or #11, #2`; `gx-core::exec::faces::door` has the controller pick among the doors that fit (an unlock: the locked ones; lock or unlock: both) and asks only when two fit; `SetFace` change `LOCK` clears the designation and a Room with no door open shows its shared type line; scenarios `an-effect-that-locks-or-unlocks-a-door-lets-its-controller-pick-the-door` and `an-effect-that-unlocks-a-door-takes-the-only-locked-one`, engine points `door-lock-leaves-open`, `door-effect-first-door`, `door-unlock-fits-open-door` | `op` | follows; gx partial: an effect on a set of Rooms still refuses |
| 709.5h, 709.5i | Triggers on unlocking a half and on fully unlocking | `gx-core::trigger::door` pends the `On::Unlock` rows of the door a `SetFace` unlock or a cast half's entry opens, and the `On::FullyUnlock` rows once both are open; scenario `a-room-triggers-as-a-door-unlocks-and-when-it-is-fully-unlocked`, engine points `unlock-trigger-skipped-on-entry`, `fully-unlock-never`; `gx-front` lowers "when you unlock this door" to `UnlocksThisDoor` and `gx-compile` builds `On::Unlock` and `On::FullyUnlock` rows (a `FullyUnlocks` that hears another Room still compiles to the refusal `engine:room trigger`) | `index` | follows; gx partial: only a Room's own fully-unlocked ability is built |
| 709.5j | A door is a half | `gx-front::lower::ability::event` lowers the unlock event as the half that holds the ability, `gx-bench::real` `trigger_door` gives each unlock row its half's door; scenario `a-real-rooms-door-trigger-is-the-half-that-holds-it`, engine point `room-door-not-the-half`; no effect counts or names doors yet (709.5f, 709.5g) | `compile` | follows; gx partial: only the unlock event reads doors |
| 710 | Group title | none | `definition` | none |
| 710.1 | Flip cards: two-part frame, normal right side up | `gx-compile::layout` flip layout, main and flipped rows | `compile` | follows; gx follows |
| 710.1a, 710.1b | Top half normal; bottom half used only when flipped | `gx-compile::layout` flipped row; scenario: `a-flip-card-uses-its-top-half-until-it-flips`; mutant `FlipShowsBottomHalf` (`cr2_layouts`) | `compile` | follows; gx follows |
| 710.1c | Colour and cost do not change on flipping; external effects still apply | `gx-view::chars` layer 0 keeps the front face's mana value | `compile` | follows; gx follows |
| 710.2 | Elsewhere, and before flipping, only the normal half | `gx-view::chars` `CHARS_BASE` read | `view` | follows; gx partial (710.2 partial) |
| 710.3 | Physical clarity of flipped status | `gx-view::seat_view` flipped bit shown | `view` | n/a: physical |
| 710.4 | Flipping is one way; a flipped permanent stays the same object | `gx-core::exec` `Flip` check; flag never clears | `op` | follows; gx follows |
| 710.5 | Choosing the alternative name | `gx-core::control::choose` name choice (`choose::kind::NAME`, `Program::choosable_names`, `Program::name_count`) | `decision` | follows; gx follows |
| 711 | Group title | none | `definition` | none |
| 711.1 | Leveler frame: striated text box, three P/T boxes | `gx-front::lower::stages` (the layout is read as a plain face whose printed size is the uppermost) | `compile` | follows; gx not-impl: no scenario cites it |
| 711.2, 711.2a, 711.2b | Level symbols are statics: band abilities and base P/T while the count is in range | `gx-front::lower::stages`: one size static and one static for each ability of a band, gated on the source's level counters | `compile` | follows; gx follows for 711.2a and 711.2b on real cards (21 of 25 faces of the release lower; scenarios `a-real-leveler-swaps-its-keyword-band-for-the-next` and `a-real-leveler-ability-works-only-in-its-band`, wrong lowerings `level-band-upper-dropped` and `level-band-activation-ungated`) and on a made-up one (scenario `a-leveler-band-applies-only-within-its-level-counter-range`, engine points `level-counters-stop-at-three` and `level-counters-wrap-past-five`; the scenario word `while-source-level LO [HI]` stands for the band's gate, two level-counter tests of one source); 711.2 itself next |
| 711.3 | Striations have no other meaning | none | `definition` | follows; gx n/a |
| 711.4 | Other abilities work normally; level up is activated | `gx-front::lower::stages` level up as an activated ability with no gate | `compile` | follows; gx partial: a real leveler levels up (scenario `a-real-leveler-swaps-its-keyword-band-for-the-next`); no wrong engine of its own |
| 711.5 | Below the first band: uppermost P/T | `gx-compile::layout` printed P/T row | `compile` | follows; gx follows (same scenario, engine point `level-counters-read-one-high`) |
| 711.6 | Off the battlefield: uppermost P/T | `gx-compile::layout` printed P/T row | `compile` | follows; gx not-impl: no scenario cites it |
| 711.7 | Class levels are not level up | `gx-compile::keyword` class bars are separate (717) | `compile` | follows; gx follows (scenario `a-class-level-bar-puts-no-level-counter-on-the-class`, engine point `class-bar-adds-level-counter`) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | 709 to 711 coverage rows | 709 follows 20 of 23; 710 and 711 follow every traced row | Split cards are one object with two faces; Rooms use designations and an unlock special action; 709.4b and c off-stack abilities unverified. |
| Forge | [`getFaceupCardStateName`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/card/Card.java#L4313) | 710 correct for display | A flipped card shows its flipped state when it has one; other states (halves) are separate named states. |
| XMage | not read | not established | |
| phase.rs | [`GameObject.flipped`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/game_object.rs#L744) | not established | A boolean on the object; behaviour not traced. |

## Scenarios

| Scenario | Proves |
|---|---|
| Discard a split card to "discard a card with mana value 4 or more": combined value counts | 709.4b |
| Fuse both halves: one spell with both halves' text | 709.4d |
| Unlock a Room's second door: unlock trigger and full-unlock trigger | 709.5e, 709.5h, 709.5i |
| Flip a flip card, then bounce it: returns unflipped | 710.2, 710.4 |
| Leveler at level 4 in a 4 to 7 band, then a level counter removed | 711.2a, 711.5 |
