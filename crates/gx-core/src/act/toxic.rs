//! `gx-core::act::toxic`: printed total toxic value and combat-damage poison
//! result (CR 702.164a-c, 120.3g).
//!
//! Printed toxic only: reads the source's copiable face (`ChEntry::copy`,
//! falling through [`chars::printed_face`] for prototyped permanents) and
//! returns `0` when the source lost all abilities (`ch_flag::LOST_ALL`) or is
//! face down (`copy_val::PROFILE`). A departed source uses the same
//! [`ChEntry`] from LKI (CR 608.2h).
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::MAX_RESULTS;
use crate::marks::link;
use gx_state::event::emit::DEALT_COMBAT;
use gx_state::event::{EmitStore, Event, EventKind as K, counter};
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::{Program, copy_val};
use gx_view::chars::{self, ch_flag};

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

/// Results of a `DamageDealt` row whose recipient is a seat (CR 120.3a,
/// 120.3b, 120.3f, 120.3g, 800.4a).
#[inline(always)]
pub(super) fn seat_results<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    src_ch: Option<&ChEntry>,
    kw: u64,
    life: Option<Event>,
    out: &mut [Event; MAX_RESULTS],
) -> usize {
    let (src, to, n) = (ev.a, ev.b, ev.c());
    let r = g.regions();
    // `n_seats` 0 (or past the layout) counts the layout's N, as `Ctx::seats`
    // does (REVIEW-main-c078104 F22).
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
        && let Some(e) = event(prog, src_ch, ev, to as u8)
    {
        put(e);
    }
    if let Some(e) = life {
        put(e);
    }
    k
}

/// Stages the poison-counter result of combat damage dealt to seat `to` by a
/// source with `kw::TOXIC` (CR 702.164c, 120.3g). Out of line and cold so
/// non-toxic damage pays only one bit test in [`super::damage_results`].
#[cold]
#[inline(never)]
pub(super) fn event(prog: &dyn Program, e: Option<&ChEntry>, ev: &Event, to: u8) -> Option<Event> {
    let n = total(prog, e?);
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
