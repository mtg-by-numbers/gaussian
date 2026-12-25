//! `gx-core::act::entering::changed`: an effect of the batch that is on a permanent as it enters
//! (CR 611.2e, 614.12).
//!
//! An `ADD_EFFECT` in the batch of the put stages its record's row after the move. The filter of a
//! replacement effect reads the rows of the batch and not their payload words, so the row's `b` names
//! the record's routine and part, as `b` names the copied value on the row of an entry copy
//! (`copying`). A flag tells the two apart.
//!
//! Cost: one pass of `rows` when the batch holds no such row (no scan per layer or per test); else
//! one scan of the batch per test of its entries.

use gx_state::event::{Event, EventKind as K};
use gx_view::ce;
use gx_view::ce::part::{Part, Program};

use crate::replace::Rows;

/// The flag of a `CeAdd` row whose `b` names the parts its object enters with.
const ENTERS: u8 = 4;

/// The record row `ev` marked as one of an object that enters with the parts from `(routine, part)`.
pub(crate) fn row(ev: Event, (routine, part): (u16, u8)) -> Event {
    ev.with_b(u32::from(routine) | u32::from(part) << 16)
        .with_flags(ev.flags() | ENTERS)
}

/// Whether `r`, a `CeAdd` row, is such a one.
#[inline]
pub(super) fn is(r: &Event) -> bool {
    r.flags() & ENTERS != 0
}

/// The rows of `rows` after move `ev` (before the next move) when the batch holds any entering
/// effect; empty otherwise.
#[inline]
pub(super) fn span<'a>(rows: &'a [Event], ev: &Event) -> &'a [Event] {
    if !rows.iter().any(|r| r.kind == K::CeAdd as u8 && is(r)) {
        return &[];
    }
    span_slow(rows, ev)
}

#[cold]
#[inline(never)]
fn span_slow<'a>(rows: &'a [Event], ev: &Event) -> &'a [Event] {
    // Engine point (CR 614.12, wrong): a replacement reads the object without the effect.
    if gx_state::mutant::on("entry-effect-unread") {
        return &[];
    }
    let me = super::made_ref(ev);
    let mv = |r: &Event| r.kind == K::ZoneMove as u8;
    let Some(i) = rows.iter().position(|r| mv(r) && super::made_ref(r) == me) else {
        return &[];
    };
    let rest = rows.get(i + 1..).unwrap_or(&[]);
    let end = rest.iter().position(mv).unwrap_or(rest.len());
    let slice = rest.get(..end).unwrap_or(&[]);
    if slice.iter().any(|r| r.kind == K::CeAdd as u8 && is(r)) {
        slice
    } else {
        &[]
    }
}

/// The parts carried by the entering-effect `CeAdd` rows inside `slice` (from [`span`]).
pub(super) fn parts_in<'a>(
    prog: &'a dyn Program,
    slice: &'a [Event],
) -> impl Iterator<Item = Part> + 'a {
    slice
        .iter()
        .filter(|r| r.kind == K::CeAdd as u8 && is(r))
        .flat_map(move |r| {
            let (routine, part) = (r.b as u16, (r.b >> 16) as u8);
            (part..part.saturating_add(ce::RECORD_PARTS)).map_while(move |i| prog.part(routine, i))
        })
}

/// Drops any staged entering-effect `CeAdd` rows starting at `from` before the next `ZoneMove`:
/// called when a move onto the battlefield is dropped or redirected elsewhere (CR 611.2e, 614.12).
#[cold]
#[inline(never)]
pub(crate) fn drop_after(rows: &mut Rows<'_>, from: usize) {
    let mut i = from;
    while i < rows.n {
        let Some(r) = rows.ev.get(i) else {
            break;
        };
        if r.kind == K::ZoneMove as u8 {
            break;
        }
        if r.kind == K::CeAdd as u8 && is(r) {
            rows.remove(i);
        } else {
            i += 1;
        }
    }
}
