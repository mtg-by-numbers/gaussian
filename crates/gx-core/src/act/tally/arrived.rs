//! `gx-core::act::tally::arrived`: per-object graveyard arrival recording
//! (`gx_state::facts::ARRIVED`, bits 61-62, id 53, `At::Graveyard`; CR 111.7,
//! 400.7, 404.1, 514.2, 707.10; owner decision 12-16), written beside
//! `DESCENDED` only when `Program::reads_arrivals()` holds.

use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::facts::{self, arrived};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::Program;

use super::{ActError, MAX_ROWS, Pre, WORDS};
use crate::control::cast::paid_object;

/// Two bits per batch row (`0` none, `1` battlefield, `2` library, `3` other):
/// 32 rows per `u64`, covering up to [`MAX_ROWS`] rows.
pub(in crate::act) type Arrived = [u64; WORDS * 2];

const NO_ARRIVED: Arrived = [0; WORDS * 2];

const _: () = assert!(WORDS * 2 * 32 >= MAX_ROWS);

/// CR 400.7, 111.7, 707.10: records a card (not a token or copy) moving into a
/// graveyard from another zone, mapped to its 2-bit [`arrived`] origin code.
pub(super) fn scan<G: EmitStore>(
    g: &mut G,
    (si, from, to): (usize, u8, u8),
    row: usize,
    pre: &mut Pre<'_>,
) {
    let n = g.regions().n;
    if to == from || zone::kind(to, n) != zone::ZoneKind::Graveyard {
        return;
    }
    let Some(s) = g.regions().slots.get(si) else {
        return;
    };
    if s.status & (zone::status::TOKEN | zone::status::COPY) != 0 {
        return;
    }
    let code = if from == zone::battlefield(n) {
        arrived::BATTLEFIELD
    } else if zone::kind(from, n) == zone::ZoneKind::Library {
        arrived::LIBRARY
    } else {
        arrived::OTHER
    };
    if let Some(w) = pre.arrived.get_or_insert(NO_ARRIVED).get_mut(row / 32) {
        *w |= u64::from(code) << ((row % 32) * 2);
        pre.any = true;
    }
}

/// Emits `Designate(id::ARRIVED, code)` in `batch` on each card that [`scan`]
/// recorded and that still sits in a graveyard after the batch's moves, and the
/// `marks::link::DISCARDED` row on one with mayhem that was discarded (CR 702.187b). With no
/// room in the link table that row is left out: the discard goes on, and the card has no
/// mayhem this turn.
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
    arr: &Arrived,
    k: &mut usize,
) -> Result<(), ActError> {
    let n = g.regions().n;
    for (wi, &word) in arr.iter().enumerate() {
        if word == 0 {
            continue;
        }
        for lane in 0..32 {
            let code = ((word >> (lane * 2)) & 3) as u8;
            if code == 0 {
                continue;
            }
            let Some(moved) = rows.get(wi * 32 + lane) else {
                continue;
            };
            let si = usize::from(ObjRef::from_u32(moved.a).slot);
            let obj = g
                .regions()
                .slots
                .get(si)
                .filter(|s| zone::kind(s.zone, n) == zone::ZoneKind::Graveyard)
                .map(|s| {
                    let o = ObjRef {
                        slot: si as u16,
                        incarnation: s.incarnation,
                    };
                    (o, s.card)
                });
            let Some((obj, card)) = obj else {
                continue;
            };
            let arrival = Event::new(K::Designate, batch)
                .with_a(obj.to_u32())
                .with_c(u32::from(facts::id::ARRIVED) | (u32::from(code) << 8));
            let discarded = moved.cause == zone::Cause::Discard as u8
                && prog.casting(card, 0).iter().any(|c| c.mayhem())
                && paid_object::room(&g.regions(), 1);
            let mark = Event::new(K::LinkSet, batch)
                .with_a(obj.to_u32())
                .with_b(u32::from(crate::marks::link::DISCARDED));
            for ev in [Some(arrival), discarded.then_some(mark)]
                .into_iter()
                .flatten()
            {
                emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit {
                    row: *k as u16,
                    err,
                })?;
                *k += 1;
            }
        }
    }
    Ok(())
}
