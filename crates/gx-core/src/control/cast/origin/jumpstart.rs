//! `gx-core::control::cast::origin::jumpstart`: casting a card with jump-start
//! from its owner's graveyard (CR 702.133a, 601.2b, 601.2h, 118.8).
//!
//! Jump-start is a static ability functioning in its owner's graveyard: the
//! owner may cast the card from there for its printed cost, discarding a card
//! from hand as an additional cost; the spell is exiled when it leaves the
//! stack ([`super::leave_to_slot`]). The sibling of [`super::retrace`]: the
//! operand is `(FACE, YARD)`, or [`OTHER`] for a half, rewritten by [`begin`] to the face with cast-as
//! mode [`JUMP_START`] so stage `COSTS` pays the discard only for this cast.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::filter::Filter;
use gx_prog::spell::{Leg, leg};
use gx_state::event::EmitStore;

use super::{JUMP_START, YARD};

/// Face nibble marking a [`YARD`] cast operand as a jump-start cast (retrace's
/// is 1).
pub(super) const FACE: u8 = 2;
/// The same for the card's face 1; its face 2 is the next.
pub(super) const OTHER: u8 = 9;

/// CR 702.133a: discard one card of any kind from the caster's hand.
pub(in crate::control::cast) const DISCARD_CARD: Leg = Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
};

/// Rewrites `(FACE, YARD)` into printed face `0`, and [`OTHER`] and one more into the faces 1 and 2, with
/// cast-as mode [`JUMP_START`]; leaves every other pair unchanged.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    match face {
        FACE if cast_as == YARD => (0, JUMP_START),
        9 | 10 if cast_as == YARD => (face - OTHER + 1, JUMP_START),
        _ => (face, cast_as),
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
