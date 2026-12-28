//! `gx-core::control::cast::price`: what a permission makes of the cost of the spell being cast as a
//! half, an inset, prototyped or as an aftermath half (CR 601.3e, 609.4b, 701.65a).
//!
//! A face like these has a cast-as mode of its own, so the mode cannot say how the cost is paid, as
//! it does for a card's printed face (`origin::exile_permit::HELD_CAST_AS`). The cast frame says it:
//! its word `ability` names an activated ability's routine and is 0 for a spell cast any other way.
//! Its bit [`GAINS_HASTE`] says that the permission gives the spell haste (CR 611.2c). Only this file
//! reads or writes that word of a spell's frame.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;

use super::{H, OBJ};
use crate::control::kind::FrameKind;
use crate::control::{Ctx, GameStore, frame_at};

/// No permission changes the cost, or the mode says how.
pub(super) const OWN: u16 = 0;
/// Mana of any type pays it (CR 609.4b).
pub(super) const ANY_TYPE: u16 = 1;
/// Mana of any colour pays it.
pub(super) const ANY_COLOUR: u16 = 2;
/// {2} is paid in its place (CR 701.65a).
pub(super) const TWO: u16 = 3;

/// Beside the price: the permanent the spell becomes gains haste until end of turn (CR 611.2c).
pub(super) const GAINS_HASTE: u16 = 0x100;
/// The bits of the price itself.
const PRICE: u16 = 0xFF;

const AT: usize = offset_of!(CastFrame, ability);

/// Writes `price` in the body of a spell's new cast frame.
pub(super) fn put(body: &mut [u8; CastFrame::SIZE - H], price: u16) {
    if let Some(b) = body.get_mut(AT - H..AT - H + 2) {
        b.copy_from_slice(&price.to_le_bytes());
    }
}

/// The price of the spell being cast in `slot`: [`OWN`] when no cast frame is open for it.
pub(super) fn of<G: GameStore>(g: &mut G, slot: u16) -> u16 {
    // Engine point (CR 609.4b, 701.65a): the way it is paid is forgotten once the cast begins.
    if gx_state::mutant::on("cast-price-forgotten") {
        return OWN;
    }
    let r = g.regions();
    let mut at = r.control.top;
    while let Some(f) = frame_at(r.frames, r.control.used, at) {
        let word = |i: usize| {
            let b = r.frames.get(usize::from(at) + i..)?.first_chunk::<4>()?;
            Some(u32::from_le_bytes(*b))
        };
        // Only a spell's frame: an ability's word is its routine.
        if f.kind == FrameKind::Cast && word(OBJ).is_some_and(|o| ObjRef::from_u32(o).slot == slot)
        {
            return word(AT).map_or(OWN, |w| w as u16 & PRICE);
        }
        at = f.below;
    }
    OWN
}

/// Whether the permission the spell of the frame at `at` is cast by gives it haste.
pub(super) fn gains_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    // Engine point (CR 611.2c): wrong, every spell cast from the top gains it.
    let any = gx_state::mutant::on("top-grant-ignores-mode")
        && cx.read(at + offset_of!(CastFrame, cast_as), 1) as u8 == super::origin::TOP;
    any || cx.read(at + AT, 2) as u16 & GAINS_HASTE != 0
}
