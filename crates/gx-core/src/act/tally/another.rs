//! `gx-core::act::tally::another`: "another creature entered this turn" (CR 603.6a, 400.7): each
//! permanent a watch of edge `ANOTHER_ENTERED` counts gets the `marks::link::OWN_ENTRY` row that
//! says for whom and by which watches, and the read takes the source's own entry off
//! ([`crate::exec::tally::read_for`]). A program without such a watch writes and reads none.

use gx_prog::spell::tally::{Watch, another_flag, edge};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;

use super::{ActError, MAX_ROWS};
use crate::control::cast::paid_object;
use crate::marks::link;
use crate::replace::ReplError;

/// The mark's value for each batch row, zero for a row no such watch counted.
pub(super) type Entries = [u16; MAX_ROWS];

fn asks(watches: &[Watch]) -> bool {
    watches.iter().any(|w| w.edge == edge::ANOTHER_ENTERED)
}

/// The empty table, when the program holds such a watch.
pub(super) fn table(watches: &[Watch]) -> Option<Entries> {
    asks(watches).then_some([0; MAX_ROWS])
}

/// Notes that watch `k` counted the permanent of batch row `row` for `seat`.
pub(super) fn note(t: &mut Entries, watches: &[Watch], (row, k): (usize, usize), seat: u8) {
    if let Some((v, f)) = t.get_mut(row).zip(another_flag(watches, k)) {
        *v |= f | u16::from(seat);
    }
}

/// Whether the link pool holds a mark for each of the batch's `entering` permanents, asked before
/// anything is written: with no room the batch is a counted capacity stall, never a permanent that
/// takes its own entry for another's.
pub(super) fn fits<G: EmitStore + ?Sized>(
    g: &mut G,
    watches: &[Watch],
    entering: &[u64],
) -> Result<(), ActError> {
    if !asks(watches) {
        return Ok(());
    }
    let n: usize = entering.iter().map(|w| w.count_ones() as usize).sum();
    if n == 0 || paid_object::room(&g.regions(), n) {
        return Ok(());
    }
    Err(ReplError::Staging.into())
}

/// Writes the marks, for which [`fits`] has made sure of the room.
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    rows: &[Event],
    batch: u16,
    t: &Entries,
    k: &mut usize,
) -> Result<(), ActError> {
    if gx_state::mutant::on("another-counts-itself") {
        return Ok(());
    }
    for (ev, &value) in rows.iter().zip(t).filter(|(_, v)| **v != 0) {
        // The row names the object as it was before it moved; the mark is the permanent's.
        let slot = (ev.a & 0xFFFF) as u16;
        let Some(incarnation) = g
            .regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
        else {
            continue;
        };
        let entered = ObjRef { slot, incarnation };
        let mark = Event::new(K::LinkSet, batch)
            .with_a(entered.to_u32())
            .with_b(u32::from(link::OWN_ENTRY) | u32::from(value) << 16);
        emit::<J, L, G>(g, d, log, &mark, &[]).map_err(|err| ActError::Emit {
            row: *k as u16,
            err,
        })?;
        *k += 1;
    }
    Ok(())
}
