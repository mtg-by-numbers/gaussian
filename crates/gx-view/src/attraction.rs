//! `gx-view::attraction`: what an Attraction is beyond its subtype (CR 718): the lights of an object, and whether a
//! card has the Attraction back.
//!
//! Design: [15-everything-in.md](../../../docs/hld/15-everything-in.md), the Attractions row.
//!
//! Cost: nothing asks in a game without a card that has lights ([`any`], one program read).

use crate::ce::part::Program;
use crate::chars;
use crate::derive::View;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Whether some card of the program is an Attraction: the one test every path of this file is behind.
#[inline]
pub fn any(prog: &dyn Program) -> bool {
    prog.attraction_subtype() != 0
}

/// The lights of the object in `slot` (index `si`), number `n` at bit `n - 1` (CR 718.1): the one reader. Named
/// reading: a copy has the lights of the card it copies, as its visit ability names those of "this Attraction" (CR
/// 702.159a, 707.2). A face-down object has none.
pub fn lights(prog: &dyn Program, v: &View<'_>, slot: &Slot, si: usize) -> u8 {
    // Engine point (CR 707.2): wrong, a copy keeps the lights of its own card.
    if gx_state::mutant::on("copied-attraction-own-lights") {
        return prog.lights(slot.card, 0);
    }
    chars::ability_face(prog, chars::copies(v.ce_orders), slot, v.chars, si)
        .map_or(0, |(card, face)| prog.lights(card, face))
}

/// Whether the object in `slot` is a card with the Attraction back (CR 718.2, 718.6), whatever it is a copy of; a
/// token or a copy of a card has no back.
pub fn has_back(prog: &dyn Program, slot: &Slot) -> bool {
    // Engine point (CR 718.6): wrong, a token has the back of what it copies.
    let no_card = slot.status & (status::TOKEN | status::COPY) != 0
        && !gx_state::mutant::on("token-has-the-attraction-back");
    // Engine point (CR 718.1): wrong, a card with the usual back has this one too.
    let any = gx_state::mutant::on("every-card-has-the-attraction-back");
    !no_card && (any || prog.lights(slot.card, 0) != 0)
}
