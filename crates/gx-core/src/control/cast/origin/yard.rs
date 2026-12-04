//! `gx-core::control::cast::origin::yard`: a permission to cast a card from
//! its owner's graveyard at its own mana cost, held while its controller
//! controls a permanent with a subtype (CR 601.3, 113.6, 604.1).
//!
//! The card's static ability functions from the graveyard (CR 113.6c,
//! 604.1), so the permission is offered there where the card lies; its
//! condition is a board fact of the controller, read by the listing. Once the
//! cast begins, the `Cast` frame's own legality check (CR 601.2e) governs it,
//! as it does the printed cast's. The spell is cast as a spell of its printed
//! face for its own mana cost (CR 118.9 does not apply: no alternative cost is
//! named), so [`super::printed_testable`] tests it as the printed cast is
//! tested, and [`super::leave_to`] sends it nowhere special: a creature spell
//! resolves onto the battlefield (CR 608.3).
//!
//! Cost: one `ViewId::Chars` pull per card with a yard record, and one walk
//! of the battlefield per such card; the pull is the derive mask's cheap
//! fresh path once the listing has pulled `chars` for its first card. A
//! program with no yard record reaches neither.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::{Listing, printed_testable};
use crate::control::{Ctx, GameStore, StepError};

/// Whether `seat` controls a phased-in battlefield permanent with subtype
/// `id` (CR 109.1, 613.1d): the condition a graveyard cast permission holds
/// on (CR 601.3, 604.1). Layer 4's changes and changeling count
/// ([`chars::has_subtype`]); a derived view that cannot be pulled is a
/// stall, never a quiet "no".
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: u16,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let f = cx.g.facts();
    let v = cx.d.view();
    for &si_u16 in zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)) {
        let si = usize::from(si_u16);
        let Some(slot) = f.slots.get(si) else {
            continue;
        };
        // CR 702.25a: a phased-out permanent is not a permanent its
        // controller controls for this.
        if slot.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, si) else {
            continue;
        };
        if e.controller() == seat && chars::has_subtype(prog, &e, id) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `seat` may cast the card `(slot, card)` of its graveyard by a
/// permission at its own mana cost now: the record's condition holds
/// ([`holds`], CR 601.3) and the printed cast's tests pass with the card's own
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
    // CR 118.6: a card with no mana cost cannot be cast at its own cost.
    if prog.face(card, 0).no_cost {
        return Ok(false);
    }
    let mut held = false;
    for record in chars::casting_active(prog, card, 0).filter(|c| c.yard()) {
        if holds(cx, seat, record.yard_subtype.wrapping_sub(1))? {
            held = true;
            break;
        }
    }
    if !held {
        return Ok(false);
    }
    printed_testable(cx, seat, (slot, card), &spell, memo, true, 0)
}
