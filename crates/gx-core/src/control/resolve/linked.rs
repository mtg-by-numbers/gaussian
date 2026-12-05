//! A delayed trigger's linked object at resolution (CR 702.84a, 603.7).
//!
//! `trigger::pend` carries a delayed record's `named` object on the
//! `TriggerPend` as a one-member event group, so the stack object holds it
//! from `TriggerPut` to `PopStack`, countered or resolved. A resolving
//! triggered ability that holds a group run reads member 0 of the `targets`
//! run here into `ctx.event_a`; a batch trigger's group does no harm. An
//! "until" return or phase-in never reaches here: `control::trigger::until` runs it
//! unplaced, with its object in `ctx.event_a` (CR 610.3, 610.3d, 610.4). No link
//! row is read or cleared at resolution.

use super::GameStore;
use crate::exec::Exec;

/// Member 0 of the event group held by the triggered ability at `si`, if any.
/// A triggered ability without a group pays one `choice_at` read.
pub(super) fn named<G: GameStore>(g: &mut G, si: Option<usize>) -> Option<u32> {
    let si = si?;
    if g.regions().slots.get(si)?.choice_at == 0 {
        return None;
    }
    let at = group_handle(g, si)?;
    let (first, _) = gx_state::event::stack_word::run(at)?;
    Exec::group_member_at(g, first).map(|o| o.to_u32())
}

/// Event-group targets-pool handle of stack ability slot `si`, if any (CR 603.2c).
#[cold]
#[inline(never)]
pub(super) fn group_handle<G: GameStore>(g: &mut G, si: usize) -> Option<u16> {
    let r = g.regions();
    gx_state::event::emit::ability_group(r.slots, r.choices, si).map(|(at, _)| at)
}
