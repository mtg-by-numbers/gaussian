//! `gx-core::control::cast::origin::foretell`: casting a foretold card
//! (CR 702.143a, 118.9): its owner "may cast it on a later turn for its
//! foretell cost rather than its mana cost", from exile.
//!
//! The special action (`control::special::foretell`, `exec` `FORETELL`)
//! marks the card it exiles face down with `marks::link::FORETOLD`, valued
//! [`value`]: the seat that may cast it and the low 13 bits of the turn it
//! was foretold in. A mark names one object, so it dies with it (CR 400.7);
//! the impulse turn sweep frees a mark whose card has left exile
//! (`exile_permit::sweep`).
//!
//! **The listing** ([`slots`], [`push`]): the impulse listing's walk
//! (`exile_permit::slots`) takes in the seat's foretold cards whose turn is
//! not this one; each is tested as the printed cast is
//! (`origin::printed_testable`: timing, targets, the total payable) with its
//! foretell cost in place of the mana cost (CR 118.9). The cast operand is
//! the impulse permission's mode with face nibble 1 ([`FACE`]); [`begin`]
//! turns it into the cast-as mode [`CAST_AS`] the frame and `PushSpell`
//! write, so [`cost`] is the cost stage `TOTAL` locks (`origin::base`) and no
//! other alternative cost is offered (CR 118.9a). The card is turned face up
//! as it is cast (`cast::begin::push_spell`, CR 406.3a).
//!
//! Cost: nothing when the links pool holds no `FORETOLD` row (one bitmap
//! test per listing); else one pass over the pool's used rows.

use gx_prog::spell::{Pips, Spell};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Listing, SlotWalk, operand};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};
use crate::marks::link::FORETOLD;
use crate::marks::used_rows;

/// The cast-as mode of a foretold card's cast (CR 702.143a): past the
/// operand's nibble (suspend has 17), written by [`begin`] only.
pub const CAST_AS: u8 = 18;

/// The face nibble that marks the impulse mode's cast as a foretold one.
pub const FACE: u8 = 1;

/// A `FORETOLD` row's value: the `seat` (3 bits) that may cast the card and
/// the low 13 bits of the `turn` it was foretold in.
pub const fn value(seat: u8, turn: u32) -> u16 {
    (seat & 7) as u16 | ((turn & 0x1FFF) as u16) << 3
}

/// Whether a row's value `v` lets `seat` cast the card in turn `turn`: its
/// seat, and a later turn than the one it was foretold in (CR 702.143a).
pub(super) fn later(v: u16, seat: u8, turn: u32) -> bool {
    // The wrong engine (scoped point `ForetoldCastSameTurn`) allows the turn
    // it was foretold in.
    (v & 7) as u8 == seat
        && ((v >> 3) as u32 != turn & 0x1FFF || gx_state::mutant::on("foretold-cast-same-turn"))
}

/// Adds to `walk` the slots of `seat`'s foretold cards in exile it may cast
/// this turn, each a live row naming the card in its current incarnation.
pub(super) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    marked(cx, seat, (FORETOLD, later), walk);
}

/// Adds to `walk` the slots of the cards in exile whose live `link` row's
/// value passes `ok(value, seat, turn)` (foretold here, plotted in `plot`).
pub(super) fn marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (link, ok): (u16, fn(u16, u8, u32) -> bool),
    walk: &mut SlotWalk,
) {
    if !crate::marks::any_mark(cx.g, link) {
        return;
    }
    let r = cx.g.regions();
    let (turn, exile) = (r.turn_plan.turn_no, zone::exile(r.n));
    for i in used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        if rec.link != link || !ok(rec.value, seat, turn) {
            continue;
        }
        let o = ObjRef::from_u32(rec.owner);
        if r.slots
            .get(usize::from(o.slot))
            .is_some_and(|s| s.incarnation == o.incarnation && s.zone == exile)
        {
            walk.insert(o.slot);
        }
    }
}

/// Whether `seat` may cast the foretold card in `slot` this turn.
pub(super) fn foretold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let mut w = SlotWalk::empty();
    slots(cx, seat, &mut w);
    holds(w, slot)
}

/// Whether the spell `o` was a foretold card before it was cast (CR 702.143c): the mark names the card
/// as it was in exile, one zone change ago, and stays until the turn's sweep.
pub(in crate::control::cast) fn was<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> bool {
    // Engine point (CR 702.143c): wrong, a spell forgets that its card was foretold.
    if !crate::marks::any_mark(g, FORETOLD) || gx_state::mutant::on("foretold-is-forgotten") {
        return false;
    }
    let r = g.regions();
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|l| {
            let card = ObjRef::from_u32(l.owner);
            let spell = zone::next_incarnation(card.incarnation);
            l.link == FORETOLD && card.slot == o.slot && spell == o.incarnation
        })
}

/// Whether `walk` holds `slot`.
pub(super) fn holds(mut w: SlotWalk, slot: u16) -> bool {
    while let Some(s) = w.pop() {
        if s == slot {
            return true;
        }
    }
    false
}

/// Pushes the cast of the foretold card `(slot, card)` for `seat` when it is
/// castable now for its foretell cost (CR 702.143a, 118.9, 601.2f, 601.2g);
/// `false` when the sink is full.
pub(super) fn push<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some(mut spell) = prog.spell(card, 0) else {
        return true;
    };
    let Some(c) = cost(prog, card, &spell) else {
        return true;
    };
    spell.cost = c;
    spell.x = 0;
    if !super::printed_testable(cx, seat, (slot, card), &spell, memo, false, 0).unwrap_or(false) {
        return true;
    }
    sink.push(code(class::CAST, operand(slot, FACE, super::EXILE_PERMIT)))
}

/// The face and cast-as mode a cast operand's `(face, cast_as)` opens a
/// frame with: a foretold cast's (face nibble [`FACE`] under the impulse
/// mode) is face 0 cast as [`CAST_AS`]; any other is unchanged.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == super::EXILE_PERMIT && face == FACE {
        (0, CAST_AS)
    } else {
        (face, cast_as)
    }
}

/// The foretell cost stage `TOTAL` locks for card `card` (CR 702.143a,
/// 118.9); `None` (unpayable) when it has none.
pub(super) fn cost(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    spell: &Spell<'_>,
) -> Option<Pips> {
    // The wrong engine (scoped point `ForetoldPaysManaCost`) locks the mana cost.
    if gx_state::mutant::on("foretold-pays-mana-cost") {
        return Some(spell.cost);
    }
    prog.foretell_cost(card)
}
