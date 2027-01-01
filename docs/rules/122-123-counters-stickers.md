# CR 122 to 123 Counters, stickers

Counters live in the slot: three inline 32-bit cells (kind 8 bits, count 24 bits)
and a spill index into the store's counter spill pool for a fourth kind and beyond; a
player's counters live in its seat record. Every change is an `AddCounters` or
`RemoveCounters` event with write-set `COUNTERS`, so `chars` (layer 7c and keyword
counters), `sba_cand` (122.3, 704.5q) and `repl_index` (shield, stun, finality)
refresh only for the slot written. A zone move resets the cells (CR 122.2).
Stickers (CR 123) are rows of the sticker pool ([15](../hld/15-everything-in.md#stickers-and-tickets-31-ids)). Mechanisms:
[store, identity and zones](../hld/01-store-identity-zones.md), [layers](../hld/06-layers.md),
[replacement](../hld/07-replacement.md), [state-based actions](../hld/09-sba.md).
Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 122 from ADD_COUNTERS op to trig_index: 13 boxes, coloured steps, decisions and stores.](img/122-123-counters-stickers-1.svg)

The probe is keyed by `AddCounters`, so stun counters see the proposed event first
(122.1d). The shield and finality rules entries are re-listed whenever a counter
moves on a battlefield permanent (`facet::COUNTERS` is a `repl_index` input), and
the hone entry whenever one moves on an attached Equipment (`ce` reads the same
facet). The dirty bit refreshes `chars`
(layer 7c and keyword counters, 122.1a, b), `sba_cand` (the +1/+1 and -1/-1 pair,
loyalty 0, defense 0) and `trig_index` (Nth-counter thresholds, 122.7) for that
slot only; a seat's counters write `SEAT_COUNTERS` instead.

| Facet | Read | Written |
|---|---|---|
| `COUNTERS` of the slot or seat | by `chars`, `sba_cand`, `repl_index`, `trig_index` entries that name a counter kind | `AddCounters`, `RemoveCounters` (a move is both, in one event batch) |
| counter spill pool free list | by `AddCounters` on spill | `AddCounters`, `RemoveCounters` |

Cost per transition: one `repl_index` probe and one cell update per counter event;
a scan of at most three cells before the spill list. No allocation: the counter spill pool
is a fixed 256-cell store region.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 122 | Group title | none | `definition` | none |
| 122.1 | A counter is a marker on an object or player | `gx-state::store` slot counter cells, seat counters; the object counter ids are `gx-view::sba_cand::counter` (`gx-compile::routine::counter` for the compiler); a filter that counts them is `gx_ir::filter::Filter::Counters`, lowered by `gx-front::lower::lanes::m1_l25`, compiled to the `COUNTERS` atom by `gx-compile::filter::counters` and read by `gx-view::sba_cand::counter::filter_count`. Counters on each of some objects, as many as each one's own number (`Effect::AddCountersEach`: power, toughness, mana value or number of colours; lowered by `gx-front::lower::lanes::counters_each`, compiled by `gx-compile::routine::counters_each`): the numbers are read and the counters staged in one batch, so no object sees another's new counters (608.2f); a number of zero or less puts none and no event happens (122.6, 107.1b); an object that left gets none while the others keep their own (608.2b) (`scenarios/105/each-of-up-to-two-creatures-gets-counters-as-many-as-its-colours.scn`, `scenarios/122/each-other-creature-you-control-gets-counters-as-many-as-its-toughness.scn`). The counters of one kind on each object of a set doubled (701.10e) or all taken off (`Effect::CountersWhole`: lowered by `gx-front::lower::arith` and `lanes::sb_remove`, compiled by `gx-compile::routine::counters_whole`): each object's number is counted and its counters changed in one batch (608.2f) (`scenarios/122/doubling-counters-on-each-creature-you-control.scn`, `scenarios/122/removing-all-counters-of-a-kind-from-all-permanents.scn`). Every kind on each object doubled (`Effect::CountersEachKind`: lowered by `gx-front::lower::counter`, compiled to `ADD_COUNTERS o, #0x200, #1`, `gx-core::exec::EACH_KIND_COUNTER`, which stages each kind the object holds with its own number times the count; objects only): the numbers are read as the events are staged in the one batch, so no object sees another's new counters (608.2f) (`scenarios/122/doubling-each-kind-of-counter-on-a-target.scn`, `scenarios/122/doubling-each-kind-on-two-targets-reads-each-number-first.scn`). Every counter of every kind taken off ("remove all counters from": `Effect::CountersWhole(_, EachKind, true)`, lowered by `sb_remove` with no kind and `All`, compiled to `REMOVE_COUNTERS o, #0x200, #1`, which stages each kind the object holds with its whole number) (`scenarios/122/removing-all-counters-takes-every-kind-off-the-target.scn`, `scenarios/122/removing-all-counters-from-all-permanents-takes-every-kind.scn`). One counter of a kind its controller picks among those there ("remove a counter from it", "choose a counter on it, put another of that kind on it"; 608.2d): `Effect::PickedCounter`, lowered by `gx-front::lower::counter::picked`, compiled by `gx-compile::routine::picked_counter`, asked by `gx-core::exec::choice::counter_kind` (`scenarios/601/a-real-counter-of-a-kind-its-controller-picks-is-removed.scn`, `scenarios/122/a-real-second-counter-of-a-picked-kind-goes-on-a-player.scn`); one more of each kind there asks nothing (`scenarios/122/a-real-ability-puts-one-more-of-each-kind-on-a-player-or-a-permanent.scn`) | `table` | follows; gx follows |
| 122.1a | +X/+Y counters change P/T | `gx-view::chars` layer 7c | `view` | follows; gx follows |
| 122.1b | Keyword counters grant their keyword | `gx-view::chars` layer 6 | `view` | follows; gx follows |
| 122.1c | Shield counters: one replacement for destruction and damage | `gx-core::replace::counters` `remove_instead`: the row becomes the removal of one counter, whatever the count; `gx-view::repl_index`'s counters module lists one damage entry and one destruction entry per battlefield permanent carrying a shield counter | `index` | follows: `scenarios/122/a-shield-counter-replaces-a-destruction.scn`; gx follows |
| 122.1d | Stun counters: one replacement for untapping | `gx-core::stun` `untap_or_unstun`, staged by the untap step (`gx-core::control::step::untap`, CR 502.3), the `UNTAP` op (`gx-core::exec` `tap_untap`), and `{Q}` untap costs (`gx-core::control::activate::costs::untap`, CR 107.6, 118.11) | `event` | follows: `scenarios/122/a-stun-counter-replaces-an-untap.scn`, `scenarios/122/a-stun-counter-replaces-an-untap-cost.scn`; gx follows |
| 122.1e | Loyalty counters | `gx-state::store` counter cell, kind loyalty | `table` | follows; gx follows |
| 122.1f | Ten poison counters lose the game | `gx-core::control::sba` | `check` | follows; gx follows |
| 122.1g | Defense counters; a Siege battle and, since the 2026-11-06 pin, any other battle with 0 defense goes to the graveyard (704.5v, 704.5w) | `gx-state::store` counter cell, kind defense | `table` | follows; gx follows |
| 122.1h | Finality counters: exile instead of the graveyard | `gx-view::repl_index` counters module: a rules entry per battlefield permanent carrying one, a `ZoneMove` to a graveyard redirected to exile (`routine::REDIRECT`) | `index` | follows: `scenarios/122/a-finality-counter-exiles-instead.scn`; gx follows |
| 122.1i | Rad counters trigger at the precombat main phase | `gx-core::control::rad` with the inherent trigger of `gx-core::trigger::inherent::rad_precombat_main`, pended by the main phase's turn-based actions (`gx-core::control::step`); the seat's counters are `gx-state::event::counter::RAD` | `event` | partial: no card reaches this yet, no `gx-front` lowering or `gx-compile` path puts rad counters on a player (only proliferate's `SEAT_RAD` reads them); scenarios `scenarios/122/rad-counters-mill-at-the-precombat-main.scn`; the rad counters are read as the ability resolves (CR 608.2h) and the condition is tested again then (CR 603.4): `scenarios/122/rad-ability-mills-the-counters-held-at-resolution.scn` (counters added in response), `scenarios/122/rad-ability-does-nothing-when-the-counters-are-gone.scn` (counters removed in response) |
| 122.1j | Hone counters on an Equipment pump the equipped creature | `gx-view::ce` stages one built-in layer-7c entry per Equipment carrying hone counters (`builtin::BUILTIN_HONE_ROUTINE`, a `from_regs` `Op::ModPt` with the `ATTACHED` filter, `hone`), its `CeEntry::value` the hone counter count (rebuilt on `facet::COUNTERS`); `gx-view::chars` walks it as +N/+0 | `view` | partial: no lowering places a hone counter (gx-ir `Counter` has PlusOne, MinusOne, Stun, Page only); scenario word only: `scenarios/122/hone-counters-pump-the-equipped-creature.scn` |
| 122.2 | Counters are not kept across zone moves | `gx-state::zone` `ZoneMove` resets the cells (exile and back: `scenarios/122/a-returned-card-has-none-of-the-counters-it-had.scn`, `MovedKeepsCounters`) | `event` | follows: `scenarios/122/counters-are-not-kept-through-a-move.scn`; gx follows |
| 122.3 | +1/+1 and -1/-1 counters cancel in pairs | `gx-core::control::sba` (704.5q) | `check` | follows; gx follows |
| 122.4 | "Can't have more than N" counters: the excess is removed | `gx-core::control::sba` (704.5r) | `check` | not-impl; gx follows: scenario `a-permanent-over-its-counter-limit-loses-the-excess` |
| 122.5 | Moving a counter | `gx-core::exec` `MOVE_COUNTERS` op (`gx-core::exec::counters`, remove then put, one event each); a move from an object without the counter, onto a target that left before resolution, or onto an object not on the battlefield moves nothing (`scenarios/122/a-real-counter-of-a-picked-kind-moves-to-a-second-creature.scn`, `scenarios/122/a-move-from-an-object-without-the-counter-moves-none.scn`, `scenarios/122/a-move-onto-a-departed-object-moves-nothing.scn`, `scenarios/122/a-move-onto-a-graveyard-card-moves-nothing.scn`, `MovedCountersCopied`, `MoveRemovesWithoutPutting`, `MoveCountersIgnoresDestZone`) | `op` | partial: exotic shapes |
| 122.6 | Counters "put on" include entering with counters | `gx-core::act::entering`: an entry's counters (`enters-with KIND N` or `x`) and the counters permanents' grants add are `AddCounters` rows in the entering batch, one per counter kind, naming the object the move makes and the seat that puts them (`gx-core::trigger::program` reads that seat for a "whenever you put counters" row); "you've put counters on it this turn": `gx-core::act::counters_put` marks the object beside each row with the seats that put any and that put a +1/+1 (`marks::link::COUNTERS_PUT`), only in a program that asks, and `gx-prog::filter::atom::COUNTERS_PUT` reads it | `event` | follows: `scenarios/122/an-entry-s-counters-are-put-by-its-controller.scn`; gx follows |
| 122.6a | Counters are put on an entering object by a player: by the effect that names one, else by the controller it enters under | `gx-core::act::entering` `entry_seat` (the seat the move makes the controller: the one an effect names, the spell's controller from the stack, the creator for a token, else the owner) writes it on the entry's `AddCounters` rows; `gx-view::ce::part::Program::entry_counter_seat` names it; `gx-core::trigger::program` tests a counters row's seat bits against it (CR 614.12) | `event` | follows: `scenarios/122/an-entry-s-counters-are-put-by-its-controller.scn`; gx follows |
| 122.7 | "When the Nth counter is put on" triggers | `gx-core::trigger::cond::counter_nth`: a counters row (`On::Counter`, condition `COUNTER_NTH`) holds when the put takes the number of that kind on the object from below N to N or more, so counters put at once pass N one time; lowered by `gx-front::lower::counter::heard` (`NthCounterHeardFromNOn`, `PutPastTheNthUnheard`) | `index` | follows: `scenarios/122/a-real-tenth-counter-is-heard-when-a-doubled-put-goes-past-it.scn`, `scenarios/122/a-real-tenth-counter-is-heard-once-until-counters-are-taken-off.scn`; gx follows |
| 122.8 | A trigger puts a departed object's counters on another: uses LKI | `gx-core::exec` counter read from the LKI record | `op` | unknown: not reached; gx not-impl: no "put its counters on" effect is lowered (`Operation::PutCounters` puts new counters only) |
| 122.9 | An activated ability puts its source's counters on another: uses LKI | `gx-core::exec` counter read from the LKI record | `op` | unknown: not reached; gx not-impl: no "put its counters on" activated effect is lowered |
| 123, 123.1, 123.4 | Stickers; "stickered" | a row of the sticker pool, `gx-state::event::emit::sticker`; the filter atom `STICKERED` with the kinds asked for | `filter` | n/a: no sticker mechanic; gx partial: 123 no scenario; `scenarios/123/a-real-copy-of-a-stickered-bear-has-no-sticker.scn` |
| 123.2, 123.2a, 123.2b, 123.2c | Sticker sheets | `gx-prog::format::deck` (ten different ones, or up to three); `gx-core::control::game::setup::part_stickers` | `event` | n/a; gx partial: 123.2, 123.2b no scenario; `scenarios/123/a-real-game-starts-with-three-sheets-of-its-player.scn` |
| 123.3, 123.3a, 123.3b, 123.3c, 123.3d | Putting a sticker, tickets | `gx-core::exec::sticker`: `CHOOSE_STICKER`, `PUT_STICKER`. No effect moves a sticker (123.3d) | `op` | n/a; gx partial: 123.3d no scenario; `scenarios/123/a-real-wall-offers-a-sticker-only-with-the-tickets-for-it.scn` |
| 123.5, 123.5a, 123.5b | Stickers go with the object to a public zone | `gx-state::event::emit::sticker` | `event` | n/a; gx partial: 123.5b no scenario; `scenarios/123/a-real-stickered-bear-keeps-its-stickers-in-the-graveyard-and-back.scn` |
| 123.5c | The owner chooses which card keeps the stickers | the first card keeps them | `event` | n/a; gx not-impl: no choice is asked |
| 123.6, 123.6a, 123.6b, 123.6c | Name stickers | `gx-view::ce::sticker` (layer 3), `gx-prog::sticker::joined` | `view` | n/a; gx partial: 123.6a no scenario; `scenarios/123/a-real-word-goes-where-its-place-says.scn` |
| 123.6d, 123.6e, 123.8a | Letters, vowels and sizes of stickers | `gx-core::exec::sticker`: `COUNT_STICKERS`; a static by `gx-prog::count::stickers_arg` | `op` | n/a; gx tested; `scenarios/123/a-real-blaze-counts-the-letter-in-its-stickers.scn` |
| 123.7, 123.7a, 123.8, 123.9 | Ability, size and art stickers | `gx-view::ce::sticker` (layers 6 and 7b) | `view` | n/a; gx partial: 123.7a no scenario; `scenarios/123/a-real-sticker-gives-persist-and-stays-on-the-creature.scn` |

## How the reference engines do it

![CR 122: gorge statuses (21 ids): follows 13, unknown 3, partial 3, not-impl 1, group title 1.](img/122-123-counters-stickers-2.svg)

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | follows 13 of 21, partial 3, not-impl 1, unknown 3 | 122.4 has no static for a counter maximum; counter moves of unusual shapes are only noted. |
| Forge | [`stateBasedAction704_5q`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/GameAction.java#L1845) | 122.3 correct | Removes the smaller count of each kind, and skips when an effect forbids removing either kind. |
| XMage | [`checkStateBasedActions`](https://github.com/magefree/mage/blob/7bbfb31587b33f070d5d5efd153ef0d0217afffa/Mage/src/main/java/mage/game/GameImpl.java#L2905) | 122.3 correct | Removes the minimum of the two counts from each permanent that has both. |
| phase.rs | [`sba.rs`](https://github.com/phase-rs/phase/blob/b14f974787d86b6b6ade67aaaed67d32d68d7fd8/crates/engine/src/game/sba.rs#L2426) | 122.3 correct | Removes pairs up to the smaller count. |

None of the three cites CR 123; all three treat stickers as absent.

## Scenarios

<details>
<summary>Full numbers: scenarios, 13 rows</summary>

| Scenario | Proves |
|---|---|
| A creature with two +1/+1 and three -1/-1 counters ends with one -1/-1 | 122.3 |
| Shield counter: damage and destruction are replaced, one counter each, and the last counter spent lets the next destroy through | 122.1c |
| Finality counter: a destroyed permanent is exiled, and a move to a hand is still a move to the hand | 122.1h |
| Rad counters mill at the precombat main phase, one life and one counter per nonland milled | 122.1i |
| Each hone counter on an Equipment gives the creature it equips +1/+0 | 122.1j |
| Stunned creature stays tapped during untap and loses the counter | 122.1d |
| "{T}, remove a page counter: draw" is offered only with the counter, and paying removes it | 602.2b |
| "{T}, remove a gold counter: draw" is offered only after a gold counter is put on the source, and paying removes it | 602.2b |
| A creature with five counter kinds keeps all five (spill pool) | 122.1 |
| A creature with +1/+1 counters bounced and recast has none | 122.2 |
| Creature enters with counters: "whenever counters are put on" triggers | 122.6a |
| Move a counter from a creature that dies in response: nothing moves | 122.5 |
| Move a counter onto a card in a graveyard: nothing moves | 122.5 |

</details>
