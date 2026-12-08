//! Self-contained arms of [`super::holds`]: the blockers-declared count and
//! mana spent to cast (CR 509.3e, 601.2h, 603.4).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use super::compare;
use gx_prog::spell::Cond;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone;

/// Whether [`gx_prog::spell::cond::MANA_SPENT`] holds (CR 601.2h, 207.2c, 603.4): mana spent
/// to cast the source or (with `EVENT_SUBJECT`) the event's subject compares
/// by `cmp` with `value`.
pub(super) fn mana_spent_holds<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    source: u32,
    ev: Option<&Event>,
) -> bool {
    c.tally_id().is_some_and(|id| {
        let obj = if id & gx_prog::filter::mana_spent::EVENT_SUBJECT != 0 {
            ev.map_or(0, |e| {
                let raw = super::super::event_object(e);
                if raw != 0
                    && e.event_kind() == Some(K::ZoneMove)
                    && gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(raw)).is_none()
                {
                    let f = ObjRef::from_u32(raw);
                    let next = ObjRef {
                        slot: f.slot,
                        incarnation: zone::next_incarnation(f.incarnation),
                    };
                    if gx_state::store::resolve(g.regions().slots, next).is_some() {
                        return next.to_u32();
                    }
                }
                raw
            })
        } else {
            source
        };
        let n = crate::mana::spent::read(g, None, obj, id as u8);
        compare(n.min(i32::MAX as u32) as i32, c.cmp, c.value)
    })
}

/// [`gx_prog::spell::cond::EVENT_N`] (CR 509.3e): the event's own count
/// compares with the value: the number of creatures blocking the attacker at
/// the declaration. An effect that adds or removes a blocker stages the same
/// row with the count before in `b` and `BLOCKERS_CHANGED` set: it holds when
/// the change makes the comparison true, so one that already held does not
/// fire again (CR 509.3e, 603.2).
pub(super) fn event_n_holds(c: &Cond, e: &Event) -> bool {
    let at = |n: u32| compare(n.min(i32::MAX as u32) as i32, c.cmp, c.value);
    at(e.c())
        && (e.flags() & crate::control::combat::BLOCKERS_CHANGED == 0
            || gx_state::mutant::on("blocker-change-refires-held-count")
            || !at(e.b))
}
