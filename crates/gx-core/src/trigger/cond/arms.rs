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
        if id & q::BY_ITSELF != 0 && !crate::mana::spent::produced_by(g, source, id as u8) {
            return false;
        }
        let n = crate::mana::spent::read(g, None, obj, id as u8);
        let vs = match id & (q::VS_POWER | q::VS_TOUGHNESS | q::VS_MANA_VALUE) {
            0 => None,
            // CR 702.191a, 208.3: the source's current power or toughness; a
            // gone source or a noncreature has none, and the test fails.
            q::VS_POWER => Some((atom::POWER, source)),
            q::VS_TOUGHNESS => Some((atom::TOUGHNESS, source)),
            // CR 202.3e: the spell's own, on the stack, with the X announced.
            // Engine point (wrong): the value of the ability's source.
            _ if gx_state::mutant::on("mana-spent-against-the-sources-value") => {
                Some((atom::MANA_VALUE, source))
            }
            _ => Some((atom::MANA_VALUE, obj)),
        };
        let rhs = if let Some((prop, of)) = vs {
            let v = d.view();
            let Some(m) = super::super::slot_of(g, of)
                .and_then(|si| chars::get(&v, si))
                .and_then(|e| count::prop_if_any(&e, prop))
            else {
                return false;
            };
            m
        } else {
            i32::from(c.value)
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

/// Whether the spell the cast event `ev` names was cast from the zone `c.value`
/// names (low byte is zone code + 1; CR 601.2a, 603.2): the event's own cause
/// byte, so no fact is kept and a game without such a card pays nothing. When
/// `EVENT_CAST_CASTER_OWNS` is set in `c.value`, also requires the cast spell's
/// owner to be its caster (its controller on the stack, CR 108.3, 401.1, 402.1,
/// 404.1). `cmp::NE` negates the combined test ("from anywhere other than its
/// caster's hand").
pub(super) fn event_cast_from<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
    c: &Cond,
    ctl: u8,
) -> bool {
    if ev.event_kind() != Some(K::CastCommitted) {
        return false;
    }
    let want = c.value & 0xff;
    let zone_ok =
        gx_state::mutant::on("cast-zone-of-event-ignored") || i16::from(ev.cause) + 1 == want;
    let caster_owns = c.value & gx_prog::spell::cond::EVENT_CAST_CASTER_OWNS == 0 || {
        let r = g.regions();
        gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| {
                let want_owner =
                    if gx_state::mutant::on("event-cast-owner-reads-trigger-controller") {
                        ctl
                    } else {
                        s.controller()
                    };
                s.owner() == want_owner
            })
    };
    let matched = zone_ok && caster_owns;
    if c.cmp == gx_prog::filter::cmp::NE && !gx_state::mutant::on("event-cast-negation-ignored") {
        !matched
    } else {
        matched
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_prog::filter::cmp;
    use gx_prog::spell::cond::{EVENT_CAST_CASTER_OWNS, EVENT_CAST_FROM};
    use gx_state::store::n2;

    fn cast(obj: ObjRef, from: u8) -> Event {
        Event::new(K::CastCommitted, 0)
            .with_a(obj.to_u32())
            .with_cause(from)
    }

    fn row(zone: u8, caster_owns: bool, negated: bool) -> Cond {
        let mut value = i16::from(zone) + 1;
        if caster_owns {
            value |= EVENT_CAST_CASTER_OWNS;
        }
        Cond {
            kind: EVENT_CAST_FROM,
            cmp: if negated { cmp::NE } else { cmp::EQ },
            value,
            ..Cond::NONE
        }
    }

    fn store_with_spell(owner: u8, controller: u8) -> (n2::Store, ObjRef) {
        let mut g = n2::Store::EMPTY;
        let o = ObjRef {
            slot: 0,
            incarnation: 1,
        };
        let s = &mut g.regions().slots[0];
        s.incarnation = 1;
        s.zone = zone::stack(2);
        s.set_owner(owner);
        s.set_controller(controller);
        (g, o)
    }

    /// CR 601.2a, 603.2: the zone is the cast event's cause byte; the row's value is the
    /// zone code + 1, and any other event fails.
    #[test]
    fn the_cast_zone_is_read_from_the_cast_event() {
        let (hand, exile) = (crate::exec::zone_code::HAND, crate::exec::zone_code::EXILE);
        let (mut g, o) = store_with_spell(0, 0);
        assert!(event_cast_from(
            &mut g,
            &cast(o, exile),
            &row(exile, false, false),
            0
        ));
        assert!(!event_cast_from(
            &mut g,
            &cast(o, hand),
            &row(exile, false, false),
            0
        ));
        assert!(event_cast_from(
            &mut g,
            &cast(o, hand),
            &row(hand, false, false),
            0
        ));
        let other = Event::new(K::Designate, 0)
            .with_a(o.to_u32())
            .with_cause(exile);
        assert!(!event_cast_from(
            &mut g,
            &other,
            &row(exile, false, false),
            0
        ));
    }

    /// CR 601.2a, 108.3, 402.1: `EVENT_CAST_CASTER_OWNS` checks that the cast
    /// spell's owner equals its caster (controller on the stack), not the
    /// trigger's controller; `cmp::NE` negates the combined test so casting an
    /// opponent's card from their hand passes "not from its caster's hand".
    #[test]
    fn caster_owns_and_negation_test_spell_owner_against_caster() {
        let (hand, exile, lib) = (
            crate::exec::zone_code::HAND,
            crate::exec::zone_code::EXILE,
            crate::exec::zone_code::LIBRARY,
        );
        // Seat 1 casts seat 1's own card while seat 0 controls the trigger.
        let (mut g_own, o_own) = store_with_spell(1, 1);
        assert!(event_cast_from(
            &mut g_own,
            &cast(o_own, hand),
            &row(hand, true, false),
            0
        ));
        assert!(!event_cast_from(
            &mut g_own,
            &cast(o_own, exile),
            &row(hand, true, false),
            0
        ));
        assert!(!event_cast_from(
            &mut g_own,
            &cast(o_own, hand),
            &row(hand, true, true),
            0
        ));
        assert!(event_cast_from(
            &mut g_own,
            &cast(o_own, exile),
            &row(hand, true, true),
            0
        ));
        assert!(event_cast_from(
            &mut g_own,
            &cast(o_own, lib),
            &row(lib, true, false),
            0
        ));

        // Seat 0 casts seat 1's card from seat 1's hand: zone matches, owner != caster.
        let (mut g_stolen, o_stolen) = store_with_spell(1, 0);
        assert!(!event_cast_from(
            &mut g_stolen,
            &cast(o_stolen, hand),
            &row(hand, true, false),
            0
        ));
        assert!(event_cast_from(
            &mut g_stolen,
            &cast(o_stolen, hand),
            &row(hand, true, true),
            0
        ));
    }
}
