//! `gx-core::control::activate::identity`: a mana ability limited to its
//! controller's commander colour identity (CR 903.4, 903.4f).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The ability's program row carries the colour bit it adds
//! (`gx_prog::spell::Ability::identity`, 0 for none); the seat's `identity`
//! byte is written once at setup (`Designate` of the commander). A seat
//! with no commander has identity 0, which is undefined (903.4f): the
//! ability adds nothing for it.
//!
//! Cost: for an ability with `identity == 0`, one compare; otherwise one
//! seat byte read.

use gx_state::event::EmitStore;
use gx_state::event::emit::commander;

/// `seat`'s commander colour identity mask (or `u8::MAX` under the mutant).
#[inline]
pub(crate) fn seat_identity<G: EmitStore>(g: &mut G, seat: u8) -> u8 {
    // Engine point (CR 903.4f): the identity limit of a mana ability is not read.
    if gx_state::mutant::on("mana-identity-limit-ignored") {
        return u8::MAX;
    }
    g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, commander::identity)
}

/// Whether an ability that needs identity bit `bit` (0: none) may be used
/// by `seat`: its commanders' colour identity has the bit (CR 903.4, 903.4f).
pub(crate) fn identity_ok<G: EmitStore>(g: &mut G, seat: u8, bit: u8) -> bool {
    bit == 0 || seat_identity(g, seat) & bit != 0
}

/// The controller of an activated ability `seat` puts on the stack from
/// source `src`: the player who activated it (CR 113.8).
pub(super) fn stack_controller<G: EmitStore>(
    g: &mut G,
    seat: u8,
    src: gx_state::store::ObjRef,
) -> u8 {
    if gx_state::mutant::on("activated-ability-owner-controls") {
        let r = g.regions();
        if let Some(s) = r.slots.get(usize::from(src.slot)) {
            return s.owner();
        }
    }
    seat
}
