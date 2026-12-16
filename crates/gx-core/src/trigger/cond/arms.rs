//! Arms of [`super::holds`]: blockers declared, mana spent (CR 509.3e, 601.2h).
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use super::{compare, compare_counts};
use gx_prog::filter::{atom, mana_spent as q};
use gx_prog::spell::Cond;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars::{self, count};
use gx_view::derive::Buffer;

/// Fills the player and object the event names into `cx` (CR 603.2, 603.4), for a
/// filter that reads them.
pub(super) fn fill_event<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    ev: Option<&Event>,
    (f, cx): (&gx_prog::filter::Filter, &mut gx_prog::filter::FilterCx),
) {
    if f.reads_event_player()
        && let Some(e) = ev
    {
        cx.event_player = super::event_seat(g, v, ev).unwrap_or(gx_prog::filter::NO_EVENT_PLAYER);
        cx.event_object = super::super::event_object(e);
    }
}

/// Whether [`gx_prog::spell::cond::MANA_SPENT`] holds (CR 601.2h, 207.2c, 603.4): mana spent
/// to cast the source or (with `EVENT_SUBJECT`) the event's subject compares
/// by `cmp` with `value`.
pub(super) fn mana_spent_holds<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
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
        let vs = id & (q::VS_POWER | q::VS_TOUGHNESS);
        let rhs = if vs == 0 {
            i32::from(c.value)
        } else {
            // CR 702.191a, 208.3: the source's current power or toughness; a
            // gone source or a noncreature has none, and the test fails.
            let prop = if vs == q::VS_POWER {
                atom::POWER
            } else {
                atom::TOUGHNESS
            };
            let v = d.view();
            let Some(m) = super::super::slot_of(g, source)
                .and_then(|si| chars::get(&v, si))
                .and_then(|e| count::prop_if_any(&e, prop))
            else {
                return false;
            };
            m
        };
        compare_counts(n.min(i32::MAX as u32) as i32, c.cmp, rhs)
    })
}

/// The X the live object `source` was cast with (CR 107.3m), 0 when it is gone
/// (read by `CAST_X` and by the resolving enters trigger's `ctx.x`).
pub(crate) fn source_cast_x<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> i32 {
    if gx_state::mutant::on("trigger-cast-x-reads-zero") {
        return 0;
    }
    let r = g.regions();
    gx_state::store::resolve(r.slots, ObjRef::from_u32(source))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| i32::from(s.cast_x))
}

/// `EVENT_N` (CR 509.3e, 603.2): the declared blocker count compares with the
/// value; a blocker change (`BLOCKERS_CHANGED`, count before in `b`) holds
/// only when the change makes it true, so a held one does not fire again.
pub(super) fn event_n_holds(c: &Cond, e: &Event) -> bool {
    let at = |n: u32| compare(n.min(i32::MAX as u32) as i32, c.cmp, c.value);
    at(e.c())
        && (e.flags() & crate::control::combat::BLOCKERS_CHANGED == 0
            || gx_state::mutant::on("blocker-change-refires-held-count")
            || !at(e.b))
}

/// Whether the spell the cast event `ev` names was cast from the zone `want`
/// names (the zone code + 1; CR 601.2a, 603.2): the event's own cause byte, so
/// no fact is kept and a game without such a card pays nothing. Engine point:
/// the zone is ignored.
pub(super) fn event_cast_from(ev: &Event, want: i16) -> bool {
    ev.event_kind() == Some(K::CastCommitted)
        && (gx_state::mutant::on("cast-zone-of-event-ignored") || i16::from(ev.cause) + 1 == want)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cast(from: u8) -> Event {
        Event::new(K::CastCommitted, 0).with_a(1).with_cause(from)
    }

    /// CR 601.2a, 603.2: the zone is the cast event's cause byte; the row's value is the
    /// zone code + 1, and any other event fails.
    #[test]
    fn the_cast_zone_is_read_from_the_cast_event() {
        let (hand, exile) = (crate::exec::zone_code::HAND, crate::exec::zone_code::EXILE);
        assert!(event_cast_from(&cast(exile), i16::from(exile) + 1));
        assert!(!event_cast_from(&cast(hand), i16::from(exile) + 1));
        assert!(event_cast_from(&cast(hand), i16::from(hand) + 1));
        let other = Event::new(K::Designate, 0).with_a(1).with_cause(exile);
        assert!(!event_cast_from(&other, i16::from(exile) + 1));
    }
}
