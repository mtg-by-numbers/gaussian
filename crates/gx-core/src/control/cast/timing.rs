//! `gx-core::control::cast::timing`: the turn and stack reads cast timing
//! takes (CR 117.1a, 307.5, 505.1): a seat header byte, an empty stack, a
//! main phase. Moved out of [`super`] unchanged (the file-length cap).

use gx_state::zone;

use super::EmitStore;

pub(super) fn header_byte<G: EmitStore>(g: &mut G, off: usize) -> u8 {
    let seat_fields = g.regions().header.seat_fields;
    seat_fields.get(off).copied().unwrap_or(0)
}

pub(super) fn stack_empty<G: EmitStore>(g: &mut G) -> bool {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
}

/// Whether the turn plan's cursor names a main phase (CR 505.1, 307.5).
pub(super) fn main_phase<G: EmitStore>(g: &mut G) -> bool {
    let c = g.regions().turn_plan.cursor;
    c == crate::control::step::id::MAIN1 || c == crate::control::step::id::MAIN2
}
