//! `gx-core::replace::source`: reads of a damage source for a replacement's
//! source clause (CR 109.2c, 205.3, 615.2).

use gx_state::event::EmitStore;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::View;

use super::slot_of;

/// Whether object `v` is on the battlefield now (only the wrong engine of CR 109.2c asks).
#[cold]
#[inline(never)]
pub(super) fn on_battlefield<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> bool {
    let Some(si) = slot_of(g, v) else {
        return false;
    };
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n))
}

/// Whether `obj` is a creature with none of subtype `subtype` (CR 205.3,
/// 615.2): the source clause of a created prevention, "a non-Spider
/// creature". A source that is not a creature, or that has left, is no
/// source this clause passes.
#[cold]
#[inline(never)]
pub(super) fn non_subtype_creature<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    obj: u32,
    subtype: u16,
) -> bool {
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let Some(e) = chars::get(ch, si) else {
        return false;
    };
    chars::types(&e) & crate::control::combat::ty::CREATURE != 0
        && (!chars::has_subtype(prog, &e, subtype)
            || gx_state::mutant::on("shield-subtype-not-rechecked"))
}
