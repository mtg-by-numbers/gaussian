# Cards with more than one face

Some cards are not one set of characteristics. A transform card has two faces, an
Adventure card is a creature with a spell cut into it, a Saga counts up through chapters,
a Room has two doors. This page says what rule each one adds, how the engine represents
it, which face it shows in each zone, and exactly what is on main today against what is
only designed.

![The engine plays the face rules of eight families, but real cards lower only for Class, Case and Prototype.](img/18-status.svg)

The short answer, as of the pin (4a4f0f51b): the engine plays the face rules for transform, modal
double-faced, Adventure, split, flip, Class, Case and Prototype cards, proven on invented
scenario cards, and the card pipeline lowers real cards of only Class, Case and Prototype.

**Since the pin, most of the rest landed.** Sagas (#2190), transform and modal double-faced cards
(#2208) and Adventure, split, fuse and aftermath cards (#2225, on the engine work of #2138) now lower,
compile and play real cards; `judge_as` in `gx-front/src/lower.rs` lets those layouts through (checked at 1f5d0c29c).
Rooms are refused by name. Day and night, bands, Prepare, Mutate, flip and meld were not re-checked
here. The figure shows main now; sections 3 to 6 are written at the pin, and their "designed, not on
main" lines are marked where a later change landed them.

<div class="stats cols3"><a class="stat" href="#1-one-card-several-faces"><span class="stat-q">Layout codes in the IR</span><span class="stat-v">14</span><span class="stat-u">normal plus 13 families</span><span class="stat-c">read in code at 4a4f0f51b</span></a><a class="stat" href="#6-what-is-on-main-and-what-is-not"><span class="stat-q">Lowered from real cards</span><span class="stat-v">4</span><span class="stat-u">normal, Class, Case, Prototype</span><span class="stat-c">read in code at 4a4f0f51b</span></a><a class="stat" href="#6-what-is-on-main-and-what-is-not"><span class="stat-q">Design lanes landed</span><span class="stat-v">0</span><span class="stat-u">of the layout designs of 2026-12-04</span><span class="stat-c">no lane commit since the design pin</span></a></div>

Read from gaussian at commit `4a4f0f51b` (2026-12-04). Card counts come from the three
layout design notes, measured by a probe at `9bd2b319f` and `d35668c84` with the layout
gate lifted; each is an upper bound, because a freed card may meet another refusal.
"Designed" means a written design and briefs, with no code on main.

## 1. One card, several faces

The engine stores a card as rows: a layout code, then one characteristics row per face
(`gx-ir` `Layout`, `gx-view` `layout`). A card in play is a slot with a **face byte** (which
row is up) and a few status bits. Nothing is copied: a transform is one `SetFace` event
that flips a bit and gives the same object a new timestamp (CR 712.15, 613.7g).

| Layout | Rows | CR |
|---|---|---|
| Split | face 0 both halves combined, 1 and 2 the halves | 709.3, 709.4 |
| Modal double-faced | front, back; either may be cast or played | 712.8b, 712.9 |
| Transforming | front, back; back only on the battlefield | 712.2, 712.6 |
| Adventure | face 0 the creature, face 1 the inset spell | 716.1 |
| Prototype | face 0 normal, face 1 the prototype values | 719.1 |

## 2. Which face is shown where

The rule problem: the same card must be one thing in a hand and another on the stack.
Layer 0 of the characteristics walk reads the slot's face byte, and a cast writes that
byte from the cast operand (slot, cast mode, face). A card with several faces lists one
cast action per castable face, so the bot sees "cast the creature" and "cast the Adventure"
as two options.

![On the stack and battlefield a card is the face it was cast or played as; elsewhere it is its front face or both halves.](img/18-face-by-zone.svg)

- A transformed permanent shows its back face but keeps its **front** face's mana value (CR 712.6d); a copy of it has its own values.
- A face-down permanent shows a profile instead of any face (CR 708.2); copying it copies the profile.
- Casting transformed (CR 712.8a) and entering the battlefield transformed (CR 712.11a) are carried through the zone move; every other move resets the face.

## 3. Transform and modal double-faced cards

Rules: a transform permanent turns over in place (CR 701.27, 712.15); a modal card is
one face or the other for its whole stay (712.8b, 712.9), and a back-face land may be
played from a hand (712.9).

**On main (engine):** the `SetFace` fold with transform and convert causes, the
`TRANSFORMED` status, cast transformed, the modal face choice at cast, playing a back
land, the "transforms" trigger, and the intrinsic defeat trigger that transforms a Siege. Thirteen scenarios under
`scenarios/712` and a set under `scenarios/701` prove them on invented cards.

**Designed at the pin (compiling two real faces, LAY-T1..T3, landed in #2208):** "transform this" and "whenever this transforms" (LAY-T4), day and night
and daybound/nightbound (LAY-T5, T6). The `SetFace` fold refuses the day-and-night cause
today. Probe: 39 of 486 transform and modal cards compile after the two-face step, up to
47 more with transform effects, 23 more with day and night (upper bounds).

## 4. Adventure and split

The Adventure card is cast as the creature or as its inset; the inset resolves into
exile "on an adventure" and the creature may be cast from there later (CR 716.3, 716.3d).

![An Adventure card is cast as its inset, waits in exile, then is cast from exile as the creature.](img/18-adventure.svg)

A split card is cast as one half; off the stack it is both halves at once (CR 709.3,
709.4). The two layouts share the same listing code, `options(layout)`, which returns up
to two (face, mode) pairs.

**On main (engine):** both layouts above, the exile carry with a per-seat
`adventures` count, copies of an Adventure spell, three split scenarios and five
Adventure scenarios.

**Designed at the pin (land play and the graveyard exits landed in #2138; real cards in #2225):**

- Playing a land from an adventure, and a spell that casts a card during resolution and picks its face (LAY-A1, LAY-A2).
- **Aftermath** (CR 702.127): the second half castable only from a graveyard, then exiled. Needs a cast mode, a hand ban, and "a spell cast from a graveyard leaves the stack only for exile" for every exit (LAY-P2, P3).
- **Fuse** (CR 702.102): cast both halves from a hand as one spell; resolve left then right, with every target rechecked first (LAY-P4). It takes the one reserve byte of the resolve frame.
- Compiling real cards of either layout (LAY-A3, LAY-P5, P6). Probe: 62 Adventure, 22 plain split, 12 aftermath, 10 fuse cards.

## 5. Sagas, counter bands, Rooms, Prepare, Mutate

At the pin all of these were **designed, not on main**. Sagas have landed since (#2190, with read ahead in #2231); the rest were not re-checked at 1f5d0c29c.

A Saga chapter is a trigger on "lore counters put on this Saga took the count from below N
to at least N", so one event may fire several chapters. Lore is a plain counter id, so
adding and removing needs no engine change.

| Mechanic | CR | Design | Probe |
|---|---|---|---|
| Saga | 715, 703.4f, 704.5s | Chapters as triggers; lore counter at precombat main; sacrifice after the last chapter | 26 of 194 |
| Station, leveler | 722, 711 | A band: abilities and base P/T while one counter kind is in a range (layer 7b, layer 4) | 43 and 21 |
| Room | 709.5 | Door state in two unused designation bits; the shown row is derived, so copies work | 21 |
| Prepare | 723 | A prepared permanent has an exile copy of its spell half that its controller may cast | 35 |
| Mutate | 702.140, 731 | One object plus a pile of components: top sets characteristics, all supply abilities; the store has the pile record, nothing writes it | 27 |

Probe counts are upper bounds. The 168 other Saga cards meet other families' refusals.
Mutate is the largest engine piece of the family.

## 6. What is on main, and what is not

<details>
<summary>Full numbers: what is on main, per family, 6 rows (1f5d0c29c)</summary>

| Family | Engine | Real cards |
|---|---|---|
| Class, Case, Prototype | built | lowered |
| Transform, modal | built | lowered (#2208) |
| Adventure, split, fuse, aftermath | built (#2138) | lowered (#2225) |
| Saga | built (#2190) | lowered |
| Room | not re-checked | refused by name |
| Bands, Prepare, Mutate, flip, meld | not re-checked | not re-checked |

</details>

The design notes were written against `9bd2b319f`; the table is main at 1f5d0c29c.

<details>
<summary>Full numbers: cards freed by each step, upper bounds from the probe (14 rows)</summary>

| Step | Cards freed (upper bound) |
|---|---|
| Saga: layout, chapters | 26 of 194 |
| Transform and modal: two faces | 39 of 486 |
| Transform effects | up to 47 more |
| Day and night | up to 23 more |
| Adventure two faces | 62 |
| Split halves | 22 |
| Aftermath | 12 |
| Fuse | 10 |
| Rooms | 21 |
| Station | 43 |
| Leveler | 21 |
| Prepare | 35 |
| Mutate | 27 |
| Flip | 3 to 8 |

</details>

<details>
<summary>Where it lives</summary>

- Layout codes: `crates/gx-ir/src/card.rs`, `crates/gx-view/src/ce/part/codes.rs`.
- Front-end layout gate: `crates/gx-front/src/lower.rs` (`judge`).
- Face byte and layer 0: `crates/gx-view/src/chars/copy.rs`.
- `SetFace`, cast modes, move carries: `crates/gx-state/src/event/emit/faces.rs`.
- Cast listing by face: `crates/gx-core/src/control/cast/faces.rs`; land play: `crates/gx-core/src/control/land.rs`.
- Adventure into exile: `crates/gx-core/src/control/resolve.rs`.
- Design notes: `design-layouts-1204.md`, `design-layouts-adventure-split-1204.md`, `design-layouts-rooms-rest-1204.md`.
- Face and copy design: `docs/hld/11-copy-faces.md`.

</details>
