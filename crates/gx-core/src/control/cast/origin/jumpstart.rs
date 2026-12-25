//! `gx-core::control::cast::origin::jumpstart`: casting a card with jump-start
//! from its owner's graveyard (CR 702.133a, 601.2b, 601.2h, 118.8).
//!
//! Jump-start is a static ability functioning in its owner's graveyard: the
//! owner may cast the card from there for its printed cost, discarding a card
//! from hand as an additional cost; the spell is exiled when it leaves the
//! stack ([`super::leave_to_slot`]). The sibling of [`super::retrace`]: the
//! operand is `(FACE, YARD)`, rewritten by [`begin`] to face 0 with cast-as
//! mode [`JUMP_START`] so stage `COSTS` pays the discard only for this cast.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::filter::Filter;
use gx_prog::spell::{Leg, leg};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;

use super::super::Way;
use super::super::costs;
use super::{JUMP_START, Listing, YARD, printed_testable};
use crate::control::{Ctx, GameStore, StepError};

/// Face nibble marking a [`YARD`] cast operand as a jump-start cast (retrace's
/// is 1).
pub(super) const FACE: u8 = 2;

/// CR 702.133a: discard one card of any kind from the caster's hand.
pub(in crate::control::cast) const DISCARD_CARD: Leg = Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
};

/// Rewrites `(FACE, YARD)` into printed face `0` with cast-as mode
/// [`JUMP_START`]; leaves every other pair unchanged.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == YARD && face == FACE {
        (0, JUMP_START)
    } else {
        (face, cast_as)
    }
}

/// The mandatory discard leg for `slot` when cast with jump-start.
pub(in crate::control::cast) fn leg<G: EmitStore>(g: &mut G, slot: u16) -> Option<Leg> {
    let cast = g
        .regions()
        .slots
        .get(usize::from(slot))
        .is_some_and(|s| s.cast_as == JUMP_START);
    // The wrong engine (point `jump-start-no-discard`) pays no discard.
    (cast && !gx_state::mutant::on("jump-start-no-discard")).then_some(DISCARD_CARD)
}

/// Whether `seat` may cast the graveyard card `(slot, card)` with jump-start
/// now: the printed cast's tests pass at its own cost and a card is there to
/// discard (CR 702.133a, 118.6, 601.2b, 601.2f, 601.2g).
pub(super) fn castable<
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
    if prog.face(card, 0).no_cost || !chars::casting_active(prog, card, 0).any(|c| c.jump_start()) {
        return Ok(false);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    if costs::count(cx, o, seat, &DISCARD_CARD)? < 1 {
        return Ok(false);
    }
    // What the walk does not find is for the judge to say (CR 601.2g).
    memo.way = Some(Way::Yard(FACE, YARD));
    let ok = memo.with_leg(cx, (seat, slot, 0), &DISCARD_CARD, |cx, memo| {
        printed_testable(cx, seat, (slot, card), &spell, memo, true, 0)
    });
    memo.way = None;
    ok
}
