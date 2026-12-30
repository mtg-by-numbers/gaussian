//! `gx-core::control::cast::origin::yard`: a permission to cast a card from
//! its owner's graveyard, or from exile, at its own mana cost, held while the condition beside
//! its record does (CR 601.3, 113.6, 604.1).
//!
//! The card's static ability functions from the graveyard (CR 113.6c,
//! 604.1), so the permission is offered there where the card lies; its
//! condition is read by the listing, its caster as "you". Once the
//! cast begins, the `Cast` frame's own legality check (CR 601.2e) governs it,
//! as it does the printed cast's. The spell is cast as a spell of its printed
//! face for its own mana cost (CR 118.9 does not apply: no alternative cost is
//! named), so [`super::printed_testable`] tests it as the printed cast is
//! tested, and [`super::leave_to`] sends it nowhere special: a creature spell
//! resolves onto the battlefield (CR 608.3).
//!
//! Cost: one condition per card with a yard record. A program with no yard
//! record reaches none.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::Casting;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars;

use super::super::affinity;
use super::{Listing, SlotWalk, own_ways};
use crate::control::{Ctx, GameStore, StepError};

/// Engine point (CR 113.6b): wrong, a permission of the graveyard is one of exile too.
fn own_by_yards() -> bool {
    gx_state::mutant::on("exile-own-by-yards")
}

/// Whether the card in `slot` is in exile.
pub(super) fn in_exile<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let r = cx.g.regions();
    let s = r.slots.get(usize::from(slot));
    s.is_some_and(|s| s.zone == zone::exile(r.n))
}

/// Adds to `walk` the cards of `seat` in exile that it may cast by their own permission
/// (CR 601.3, 113.6, 109.5): face up, as a card exiled face down has no abilities (CR 406.3).
#[cold]
#[inline(never)]
pub(super) fn exiled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    for &s in zone::segment(r.order, r.zones, r.index, zone::exile(r.n)) {
        let own = r.slots.get(usize::from(s)).is_some_and(|x| {
            // Engine point (CR 109.5): wrong, whoever is asked may cast it.
            (x.owner() == seat || gx_state::mutant::on("exile-own-anybodys"))
                // Engine point (CR 406.3): wrong, a card exiled face down has its abilities.
                && (x.status & status::FACE_DOWN == 0
                    || gx_state::mutant::on("exile-own-face-down"))
                && x.status & (status::TOKEN | status::COPY) == 0
                && chars::casting_active(prog, x.card, 0)
                    .any(|c| c.exile_own || (c.yard() && own_by_yards()))
        });
        if own {
            walk.insert(s);
        }
    }
}

/// Whether `seat` may cast the card `(slot, card)` of its graveyard, or of its own in exile, by a
/// permission at its own mana cost now: the record's condition holds
/// ([`affinity::holds`], CR 601.3) and the printed cast's tests pass with the card's own
/// cost (CR 118.6, 601.2f, 601.2g).
pub(super) fn yard_castable<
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
    let prog = cx.env.derive.prog;
    let Some(spell) = prog.spell(card, 0) else {
        return Ok(false);
    };
    let mut held = false;
    let exiled = in_exile(cx, slot);
    let any = own_by_yards();
    let from = |c: &&Casting| {
        if exiled {
            c.exile_own || (any && c.yard())
        } else {
            c.yard()
        }
    };
    for record in chars::casting_active(prog, card, 0).filter(from) {
        if affinity::holds(cx, (seat, slot), (card, 0), record)? {
            held = true;
            break;
        }
    }
    // CR 113.10: a permission the card was given has no condition of its own.
    if !held && !exiled {
        held = super::given::was_given(cx, slot, Casting::yard);
    }
    if !held {
        // CR 601.3, 702.152a, 702.185a: cast from graveyard using its blitz or warp cost alone.
        if !exiled && chars::casting_active(prog, card, 0).any(Casting::yard_alt) {
            return super::alt_cast::own_castable(cx, (seat, slot, card, 0), false, memo, false);
        }
        return Ok(false);
    }
    Ok(own_ways(cx, seat, (slot, card, 0), &spell, memo))
}
