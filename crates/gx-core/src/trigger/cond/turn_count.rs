//! [`cond::OBJ_TURN_NTH`](gx_prog::spell::cond::OBJ_TURN_NTH): a per-object
//! this-turn count stored in the links pool under a per-turn link id
//! (`marks::link::PER_TURN`), compared by `cmp` with `value`, read after the
//! event (CR 603.2, 514.2, 400.7).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::Cond;
use gx_state::event::{EmitStore, Event};

/// Whether the event's object's per-turn count under the link id in `c`'s
/// filter slot compares by `c.cmp` with `c.value` (0 when no record exists for
/// that incarnation and link); for [`gx_prog::spell::first_targeted`], whether it was no target before the
/// event this turn. Returns false when there is no event, no event
/// object, or no link id in `c`.
pub(super) fn obj_turn_nth<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    seen: Option<(&Event, &[Event])>,
) -> bool {
    let Some((e, _)) = seen else {
        return false;
    };
    let Some(link) = c.link_id() else {
        return false;
    };
    let obj = super::super::event_object(e);
    if obj == 0 {
        return false;
    }
    // CR 603.2: the seats whose spells or abilities had it as a target before this one.
    if link == crate::marks::link::TARGETED_TURN {
        let of = if c.value == 0 {
            !0
        } else {
            1 << (e.seat() & 7)
        };
        return crate::marks::link_value(g, obj, link) & of == 0;
    }
    // CR 603.2: whether what the row names was noted before, not whether anything else is.
    if link == crate::marks::link::DONE_THIS_TURN {
        let any = gx_state::mutant::on("tapped-turn-reads-any-mark");
        let bits = if any { !0 } else { c.value as u16 };
        return !crate::marks::done::has(g, obj, bits);
    }
    let count = if link == crate::marks::link::ATTACKS_TURN {
        crate::marks::attacks::of(g, obj).times
    } else {
        crate::marks::link_value(g, obj, link)
    };
    super::compare(i32::from(count), c.cmp, c.value)
}
