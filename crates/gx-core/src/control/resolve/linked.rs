//! A delayed trigger's linked object at resolution (CR 702.84a, 603.7).
//!
//! `trigger::pend` carries a delayed record's `named` object on the
//! `TriggerPend` as a one-member event group, so the stack object holds it
//! from `TriggerPut` to `PopStack`, countered or resolved. Only a named-object
//! group (`GROUP_NAMED_BIT`: Ward/Exalted/Flanking or a non-program delayed
//! `named` trigger) reads member 0 of its `targets` run into `ctx.event_a`; a
//! compiled trigger's event group keeps `ctx.event_a` free for its event player
//! seat (`REF_SEAT` / `departed_seat`, CR 603.2, 603.10a, 608.2h). An
//! "until" return or phase-in never reaches here: `control::trigger::until` runs it
//! unplaced, with its object in `ctx.event_a` (CR 610.3, 610.3d, 610.4). No link
//! row is read or cleared at resolution.

use super::GameStore;
use crate::exec::Exec;

/// Member 0 of a named-object group held by the triggered ability at `si`, if
/// any (`GROUP_NAMED_BIT`: Ward/Exalted/Flanking and non-program delayed
/// `named` triggers, CR 603.7, 610.3, 702.21a). A compiled trigger's event
/// group carries `GROUP_NAMED_BIT == 0`, so its `ctx.event_a` stays the
/// event's player seat (`REF_SEAT` / `departed_seat`, CR 603.2, 603.10a,
/// 608.2h). A triggered ability without a group pays one `choice_at` read.
pub(super) fn named<G: GameStore>(g: &mut G, si: Option<usize>) -> Option<u32> {
    let si = si?;
    if g.regions().slots.get(si)?.choice_at == 0 {
        return None;
    }
    let is_named = {
        let r = g.regions();
        gx_state::event::emit::ability_group_is_named(r.slots, r.choices, si)
    };
    // Engine point (CR 303.4, 503.1, 603.10a, 608.2h): read member 0 of any
    // event group into `ctx.event_a`, shadowing the event's player seat.
    if !is_named && !gx_state::mutant::on("group-overrides-event-player") {
        return None;
    }
    let at = group_handle(g, si)?;
    let (first, _) = crate::trigger::held::group_run(g.regions().targets, at)?;
    Exec::group_member_at(g, first).map(|o| o.to_u32())
}

/// Event-group targets-pool handle of stack ability slot `si`, if any (CR 603.2c).
#[cold]
#[inline(never)]
pub(super) fn group_handle<G: GameStore>(g: &mut G, si: usize) -> Option<u16> {
    // Engine point (CR 603.10): wrong, the resolving trigger reads no event group.
    if gx_state::mutant::on("event-group-dropped") {
        return None;
    }
    let r = g.regions();
    gx_state::event::emit::ability_group(r.slots, r.choices, si).map(|(at, _)| at)
}
