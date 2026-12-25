//! `gx-core::act::entering::changed`: an effect of the batch that is on a permanent as it enters
//! (CR 611.2e, 614.12).
//!
//! An `ADD_EFFECT` in the batch of the put stages its record's row after the move. The filter of a
//! replacement effect reads the rows of the batch and not their payload words, so the row's `b` names
//! the record's routine and part, as `b` names the copied value on the row of an entry copy
//! (`copying`). A flag tells the two apart.
//!
//! Cost: nothing for a batch with no such row; else one scan of the batch per test of its entries.

use gx_state::event::{Event, EventKind as K};
use gx_view::ce;
use gx_view::ce::part::{Part, Program};

/// The flag of a `CeAdd` row whose `b` names the parts its object enters with.
const ENTERS: u8 = 4;

/// The record row `ev` marked as one of an object that enters with the parts from `(routine, part)`.
pub(crate) fn row(ev: Event, (routine, part): (u16, u8)) -> Event {
    ev.with_b(u32::from(routine) | u32::from(part) << 16)
        .with_flags(ev.flags() | ENTERS)
}

/// Whether `r`, a `CeAdd` row, is such a one.
pub(super) fn is(r: &Event) -> bool {
    r.flags() & ENTERS != 0
}

/// The parts the batch `rows` puts on the object the move `ev` makes, as it enters: the rows after that
/// move, before the next one.
pub(super) fn parts<'a>(
    prog: &'a dyn Program,
    rows: &'a [Event],
    ev: &Event,
) -> impl Iterator<Item = Part> + 'a {
    let me = super::made_ref(ev);
    let mv = |r: &Event| r.kind == K::ZoneMove as u8;
    // Engine point (CR 614.12, wrong): a replacement reads the object without the effect.
    let from = rows
        .iter()
        .position(|r| mv(r) && super::made_ref(r) == me)
        .filter(|_| !gx_state::mutant::on("entry-effect-unread"))
        .map_or(rows.len(), |i| i + 1);
    rows.iter()
        .skip(from)
        .take_while(move |r| !mv(r))
        .filter(|r| r.kind == K::CeAdd as u8 && is(r))
        .flat_map(move |r| {
            let (routine, part) = (r.b as u16, (r.b >> 16) as u8);
            (part..part.saturating_add(ce::RECORD_PARTS)).map_while(move |i| prog.part(routine, i))
        })
}
