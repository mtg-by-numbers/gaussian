//! `gx-core::control::cast::origin::turn_permit`: a card its controller may
//! cast from the graveyard or from exile until the turn ends (CR 601.3,
//! 406.3a).
//!
//! A resolving ability that says "you may cast that card from your graveyard
//! this turn" marks the card for its controller (`MAY_CAST`,
//! `marks::link::CAST_THIS_TURN`, the row's value the seat). The card is not
//! given a way to be cast: the permission is a store fact, so [`list`] reads
//! the marks and offers the card the mark names, where it lies, for as long
//! as the mark lives.
//!
//! The offer is the printed cast's, at the card's own mana cost:
//! [`super::printed_testable`] is the same test a flashback or a yard
//! permission's cast gets, so the permission changes no timing (CR 601.3: a
//! creature card is offered only when the stack is empty in the acting
//! seat's main phase, CR 302.1) and names no cost to replace (CR 118.9 does
//! not apply). The cast operand carries the cast-as mode [`super::TURN`], so
//! `origin::base` locks the printed cost and [`super::leave_to`] sends the
//! spell nowhere special: a creature spell resolves onto the battlefield
//! (CR 608.3), and a card with no mana cost is unpayable (CR 118.6).
//!
//! A mark names one object by slot and incarnation, so it dies with its
//! object: a card that leaves the graveyard and comes back is a new object
//! (CR 400.7) and the permission is gone. A mark whose turn has ended is
//! freed by the turn sweep when any turn begins (CR 514.2).
//!
//! Cost: nothing at all when the links pool holds no live row (one bitmap
//! test, the hot path of every listing); else one pass over the pool's used
//! rows to collect the marked slots of this seat, then one test per marked
//! card, ascending by slot so the listing stays sorted.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone;

use super::super::{Listing, SlotWalk, operand};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};
use crate::marks::link::CAST_THIS_TURN;

/// The graveyard or exile slots of `seat` whose card a live `CAST_THIS_TURN`
/// row marks for that seat, ascending (CR 601.3, 406.3a): the permission
/// names the card, and a card an effect exiled for its holder to play this
/// turn keeps it (`MAY_CAST` after the exile).
pub(super) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> SlotWalk {
    let mut walk = SlotWalk::empty();
    let r = cx.g.regions();
    let grave = zone::graveyard(usize::from(seat));
    let exile = zone::exile(r.n);
    // `used_rows`' rows, lowest first, walked word by word in place.
    let rows = r.links.len();
    let words = rows.div_ceil(32).min(r.links_free.len());
    for (w, &word) in r.links_free.iter().take(words).enumerate() {
        let mut live = !word;
        while live != 0 {
            let i = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            if i < rows {
                mark_row(r.links.get(i), (seat, grave, exile), r.slots, &mut walk);
            }
        }
    }
    walk
}

/// Adds the slot `rec` marks for `seat`, when it is a live `CAST_THIS_TURN`
/// row naming a card still in `seat`'s graveyard or in exile.
#[inline(always)]
fn mark_row(
    rec: Option<&LinkedAbilityRecord>,
    (seat, grave, exile): (u8, u8, u8),
    slots: &[Slot],
    walk: &mut SlotWalk,
) {
    let Some(rec) = rec else {
        return;
    };
    if rec.link != CAST_THIS_TURN || rec.value != u16::from(seat) {
        return;
    }
    // CR 400.7: the mark names one object, and only that one. A card that
    // moved is a new object, and one that left the graveyard is not
    // offered from it.
    let o = ObjRef::from_u32(rec.owner);
    let Some(s) = slots.get(usize::from(o.slot)) else {
        return;
    };
    if s.incarnation == o.incarnation && (s.zone == grave || s.zone == exile) {
        walk.insert(o.slot);
    }
}

/// Whether the marked card `(slot, card)` is castable by `seat` now, and if
/// so its `class::CAST` code pushed; `false` when the sink is full. A card
/// with no mana cost is unpayable at its own cost (CR 118.6). A stall while
/// testing one card under-lists that cast, as the casting records' listing
/// does (`super::others`); the printed cast's own listing reports its stalls.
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
    if cx.env.derive.prog.face(card, 0).no_cost {
        return true;
    }
    if !castable(cx, seat, (slot, card), memo).unwrap_or(false) {
        return true;
    }
    sink.push(code(class::CAST, operand(slot, 0, super::TURN)))
}

/// Whether `seat` may cast the marked card `(slot, card)` now: the printed
/// cast's tests at the card's own cost (CR 118.6, 601.2f, 601.2g, 601.3).
fn castable<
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
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let Some(spell) = cx.env.derive.prog.spell(card, 0) else {
        return Ok(false);
    };
    super::printed_testable(cx, seat, (slot, card), &spell, memo, true, 0)
}
