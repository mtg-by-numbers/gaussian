//! `gx-core::act::toxic`: total toxic value and combat-damage poison result
//! (CR 702.164a-c, 120.3g, 613.1f).
//!
//! The printed value comes from the source's copiable face (`ChEntry::copy`,
//! falling through [`chars::printed_face`] for prototyped permanents) and is
//! `0` when the source lost all abilities (`ch_flag::LOST_ALL`) or is face
//! down (`copy_val::PROFILE`). A departed source uses the same [`ChEntry`]
//! from LKI (CR 608.2h) and reads the printed value alone.
//!
//! A toxic granted by an effect lives in the layer-6 `ce` entries, never in a
//! `ChEntry` field (48 of 48 bytes): [`total_now`] replays them in walk order,
//! as the ward replay does, adding each grant's value and clearing on a loss
//! (CR 613.1f, 613.7).
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::MAX_RESULTS;
use crate::marks::link;
use crate::trigger::keyword::{Keywords, WardRead, ce_reaches_slot, strip_set};
use gx_state::event::emit::DEALT_COMBAT;
use gx_state::event::{EmitStore, Event, EventKind as K, counter};
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::{self, ObjRef};
use gx_view::ce;
use gx_view::ce::part::{Op as CeOp, Program, copy_val, layer};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::View;

/// Printed total toxic value of the source represented by `e` (CR 702.164b).
pub(super) fn total(prog: &dyn Program, e: &ChEntry) -> u8 {
    if e.flags & ch_flag::LOST_ALL != 0 {
        return 0;
    }
    let face = copy_val::face(e.copy);
    if face & copy_val::PROFILE != 0 {
        return 0;
    }
    let card = copy_val::card(e.copy);
    let printed = chars::printed_face(prog, card, face);
    prog.face(card, printed).toxic
}

/// Total toxic value of a live source at the damage event (CR 702.164a-b,
/// 613.1f): the printed value plus every layer-6 grant that reaches `si`,
/// replayed in walk order; `RemoveAll` or `RemoveKeywords` naming toxic clears
/// the total, and a later grant applies after it (613.6, 613.7).
pub(crate) fn total_now(rd: &WardRead<'_>, si: usize, e: &ChEntry) -> u8 {
    let mut sum = u16::from(total(rd.prog, e));
    let (stripped, ns) = strip_set(rd);
    let dead = stripped.get(..ns).unwrap_or(&[]);
    let mut kws = Keywords::before(rd, e);
    for ce_e in ce::entries(rd.v) {
        if ce_e.layer != layer::L6 {
            continue;
        }
        let kw = kws.at(rd, si, &ce_e);
        let Some(p) = ce::part_of(rd.prog, ce_e.routine, ce_e.part) else {
            continue;
        };
        // CR 613.8a: a stripped static never applies, whatever its op.
        if store::resolve(rd.slots, ObjRef::from_u32(ce_e.src)).is_some_and(|s| dead.contains(&s)) {
            continue;
        }
        match p.op {
            CeOp::RemoveAll if ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) => {
                sum = 0;
                kws.apply(&p);
            }
            CeOp::RemoveKeywords if ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) => {
                if p.arg & kw::TOXIC != 0 {
                    sum = 0;
                }
                kws.apply(&p);
            }
            CeOp::AddKeywords if ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) => {
                if p.arg & kw::TOXIC != 0 {
                    let add = u16::from(((p.arg >> chars::TOXIC_ARG) & 0xFF) as u8);
                    sum = (sum + add).min(255);
                }
                kws.apply(&p);
            }
            _ => {}
        }
    }
    sum as u8
}

/// Whether the `ce` view holds any layer-6 entry: with none, the printed total
/// stands and no replay runs.
#[inline]
fn has_layer6(v: &View<'_>) -> bool {
    ce::entries(v).any(|e| e.layer == layer::L6)
}

/// Results of a `DamageDealt` row whose recipient is a seat (CR 120.3a,
/// 120.3b, 120.3f, 120.3g, 800.4a).
#[inline(always)]
pub(super) fn seat_results<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    v: &View<'_>,
    ev: &Event,
    src_ch: Option<&ChEntry>,
    kw: u64,
    out: &mut [Event; MAX_RESULTS],
) -> usize {
    let (src, to, n) = (ev.a, ev.b, ev.c());
    let (seats, left) = {
        let r = g.regions();
        // `n_seats` 0 (or past the layout) counts the layout's N, as
        // `Ctx::seats` does (REVIEW-main-c078104 F22).
        let seats = r
            .header
            .seat_fields
            .first()
            .map(|&k| usize::from(k))
            .filter(|k| (1..=r.n).contains(k))
            .unwrap_or(r.n);
        let left = r
            .header
            .seat_fields
            .get(core::mem::offset_of!(
                gx_state::store::d13_multiplayer::SeatHeader,
                left
            ))
            .copied()
            .unwrap_or(0);
        (seats, left)
    };
    if to as usize >= seats || left & (1 << (to & 7)) != 0 {
        return 0;
    }
    let hit = if kw & chars::kw::INFECT != 0 {
        Event::new(K::AddCounters, ev.batch)
            .with_seat(to as u8)
            .with_c(u32::from(counter::POISON) | n.min(0xFFFF) << 8)
    } else {
        Event::lose_life(ev.batch, to as u8, n, src)
    };
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(o) = out.get_mut(k) {
            *o = e;
            k += 1;
        }
    };
    // The combat-damage record (CR 510.2, 120.3a; D-M1S-1): this row is what
    // was really dealt, so its settlement writes the seat mask in one per-turn
    // link row. `LinkSet` allocates the row or rewrites the same (owner, link),
    // so a second recipient accumulates into the one row.
    if n != 0 && ev.flags() & DEALT_COMBAT != 0 {
        let seat = 1u16 << (to & 15);
        let mask = crate::marks::damage_seats(g, src) | seat;
        put(Event::new(K::LinkSet, ev.batch)
            .with_a(src)
            .with_b(u32::from(link::DAMAGE_SEAT) | u32::from(mask) << 16));
    }
    put(hit);
    if kw & chars::kw::TOXIC != 0
        && ev.flags() & 1 != 0
        && let Some(e) = event(g, prog, v, src_ch, ev, to as u8)
    {
        put(e);
    }
    // CR 120.3f, 702.15b: lifelink gains the source's controller `n` in the
    // same batch.
    if let Some(c) = src_ch
        .filter(|_| kw & chars::kw::LIFELINK != 0)
        .map(|e| e.controller())
    {
        put(Event::gain_life(ev.batch, c, n, src));
    }
    k
}

/// Stages the poison-counter result of combat damage dealt to seat `to` by a
/// source with `kw::TOXIC` (CR 702.164c, 120.3g). Out of line and cold so
/// non-toxic damage pays only one bit test in [`super::damage_results`].
#[cold]
#[inline(never)]
pub(super) fn event<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    v: &View<'_>,
    e: Option<&ChEntry>,
    ev: &Event,
    to: u8,
) -> Option<Event> {
    let e = e?;
    let r = g.regions();
    // A source that has left the battlefield has no slot to replay: the printed
    // value stands (CR 608.2h). Combat damage is staged while the source is
    // live, so the replay runs there.
    let live = store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from);
    let n = match live {
        Some(si) if has_layer6(v) => {
            let rd = WardRead {
                slots: r.slots,
                spill: r.counter_spill,
                links: r.links,
                links_free: r.links_free,
                ce_recs: r.ce,
                locked: r.locked,
                v,
                prog,
                seats: r.seats,
            };
            total_now(&rd, si, e)
        }
        _ => total(prog, e),
    };
    if n == 0 {
        return None;
    }
    Some(
        Event::new(K::AddCounters, ev.batch)
            .with_seat(to)
            .with_c(u32::from(counter::POISON) | u32::from(n) << 8),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_view::ce::part::{Face, Part, Static};

    struct Stub;

    impl Program for Stub {
        fn face(&self, card: u16, face: u8) -> Face {
            Face {
                toxic: if card == 10 && face == 0 { 3 } else { 0 },
                ..Face::default()
            }
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
    }

    #[test]
    fn total_reads_copy_and_respects_lost_all_and_face_down() {
        let mut e = ChEntry {
            copy: copy_val::pack(10, 0, 0),
            ..ChEntry::ZERO
        };
        assert_eq!(total(&Stub, &e), 3);

        e.flags = ch_flag::LOST_ALL;
        assert_eq!(total(&Stub, &e), 0);

        e.flags = 0;
        e.copy = copy_val::pack(10, copy_val::PROFILE, 0);
        assert_eq!(total(&Stub, &e), 0);
    }
}
