//! `gx-core::act::tally::arrived`: per-object graveyard arrival recording
//! (`gx_state::facts::ARRIVED`, bits 61-63, id 53, `At::Graveyard`; CR 111.7,
//! 400.7, 404.1, 514.2, 707.10; owner decision 12-16), written beside
//! `DESCENDED` only when `Program::reads_arrivals()` holds.

use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::facts::{self, arrived};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};

use super::{ActError, MAX_ROWS, Pre, WORDS};

/// Four bits per batch row, an [`arrived`] code: 16 rows per `u64`, covering up to [`MAX_ROWS`] rows.
pub(in crate::act) type Arrived = [u64; WORDS * 4];

const NO_ARRIVED: Arrived = [0; WORDS * 4];

const _: () = assert!(WORDS * 4 * 16 >= MAX_ROWS);

/// CR 400.7, 111.7, 707.10: records a card (not a token or copy) moving into a
/// graveyard from another zone by `ev`, mapped to its [`arrived`] code.
pub(super) fn scan<G: EmitStore>(
    g: &mut G,
    ev: &Event,
    (si, from, to, row): (usize, u8, u8, usize),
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
        // CR 701.17a: only the keyword action mills; another text puts cards from a library too.
        if ev.cause == Cause::Mill as u8 {
            arrived::MILLED
        } else {
            arrived::LIBRARY
        }
    } else if ev.cause == Cause::Discard as u8 || discarded_into_exile(g, si, from) {
        arrived::DISCARDED
    } else {
        arrived::OTHER
    };
    if let Some(w) = pre.arrived.get_or_insert(NO_ARRIVED).get_mut(row / 16) {
        *w |= u64::from(code) << ((row % 16) * 4);
        pre.any = true;
    }
}

/// Whether the card in slot `si` was discarded into exile and its madness trigger has not resolved
/// (CR 702.35a): it is put into its graveyard then, unless it is cast. If that trigger is countered, the
/// card is still one discarded this turn, until the turn ends and the mark with it. The mark of a rebound spell
/// has a value (`trigger::madness`).
fn discarded_into_exile<G: EmitStore>(g: &mut G, si: usize, from: u8) -> bool {
    use crate::marks::{link, used_rows};
    let r = g.regions();
    if from != zone::exile(r.n) || gx_state::mutant::on("madness-forgets-discard") {
        return false;
    }
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    let incarnation = s.incarnation;
    let obj = ObjRef {
        slot: si as u16,
        incarnation,
    }
    .to_u32();
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|l| l.link == link::MADNESS && l.owner == obj && l.value == 0)
}

/// Emits `Designate(id::ARRIVED, code)` in `batch` on each card that [`scan`]
/// recorded and that still sits in a graveyard after the batch's moves.
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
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
        for lane in 0..16 {
            let code = ((word >> (lane * 4)) & 0xF) as u8;
            if code == 0 {
                continue;
            }
            let Some(moved) = rows.get(wi * 16 + lane) else {
                continue;
            };
            let si = usize::from(ObjRef::from_u32(moved.a).slot);
            let obj = g
                .regions()
                .slots
                .get(si)
                .filter(|s| zone::kind(s.zone, n) == zone::ZoneKind::Graveyard)
                .map(|s| ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                });
            let Some(obj) = obj else {
                continue;
            };
            let arrival = Event::new(K::Designate, batch)
                .with_a(obj.to_u32())
                .with_c(u32::from(facts::id::ARRIVED) | (u32::from(code) << 8));
            emit::<J, L, G>(g, d, log, &arrival, &[]).map_err(|err| ActError::Emit {
                row: *k as u16,
                err,
            })?;
            *k += 1;
        }
    }
    Ok(())
}
