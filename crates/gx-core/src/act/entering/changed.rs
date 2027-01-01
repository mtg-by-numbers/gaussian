//! `gx-core::act::entering::changed`: an effect of the batch that is on a permanent as it enters
//! (CR 611.2e, 614.12).
//!
//! An `ADD_EFFECT` in the batch of the put stages its record's row after the move. The filter of a
//! replacement effect reads the rows of the batch and not their payload words, so the row's `b` names
//! the record's routine and part, as `b` names the copied value on the row of an entry copy
//! (`copying`). A flag tells the two apart.
//!
//! What a permanent makes of the others that enter ([`made`]) is such a row too, staged as the entry is.
//!
//! Cost: one pass of `rows` when the batch holds no such row (no scan per layer or per test); else
//! one scan of the batch per test of its entries.

use gx_state::event::emit::CE_ADD_MADE;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_state::zone::Cause;
use gx_view::ce;
use gx_view::ce::part::{Part, Program};
use gx_view::derive::{Buffer, PullCx, Source};

use crate::replace::{ReplError, Rows};

/// The flag of a `CeAdd` row whose `b` names the parts its object enters with.
const ENTERS: u8 = 4;

/// The record row `ev` marked as one of an object that enters with the parts from `(routine, part)`.
/// Behind a gate ([`super::when`]) it is one only if the object passes the test.
pub(crate) fn row(ev: Event, (routine, part): (u16, u8)) -> Event {
    ev.with_b(u32::from(routine) | u32::from(part) << 16)
        .with_flags(ev.flags() | ENTERS)
}

/// The row of what a permanent on the battlefield makes the object `me`, that `ctl` will control, as it
/// enters (CR 614.1c, 614.12): the parts from `(routine, part)`, the first of layer `layer`, into the free
/// record `k`. Its record stands in the row and not in staged words, as such a row is made for tokens too,
/// whose number a replacement effect of the same batch may change.
pub(super) fn made(
    (me, ctl, batch): (u32, u8, u16),
    (routine, part): (u16, u8),
    (layer, k): (u8, usize),
) -> Event {
    row(Event::new(K::CeAdd, batch), (routine, part))
        .with_a(me)
        .with_b(u32::from(routine) | u32::from(part) << 16 | u32::from(layer) << 24)
        .with_c(k as u32)
        .with_seat(ctl)
        .with_flags(ENTERS | CE_ADD_MADE)
}

/// Whether the staged row `r` holds its record itself ([`made`]).
#[inline]
pub(crate) fn is_made(r: &Event) -> bool {
    r.kind == K::CeAdd as u8 && r.flags() & CE_ADD_MADE != 0
}

/// Whether `r` indexes no payload words: such a record, or a patch that its row says whole.
#[inline]
pub(crate) fn whole(r: &Event) -> bool {
    is_made(r) || r.kind == K::PatchAdd as u8 && r.flags() & CE_ADD_MADE != 0
}

/// Whether `r`, a `CeAdd` row, is such a one.
#[inline]
pub(crate) fn is(r: &Event) -> bool {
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

/// The parts carried by the entering-effect `CeAdd` rows inside `slice` (from [`span`]), up to the first
/// whose gate is not settled: what stands behind a gate is not on the object yet.
pub(super) fn parts_in<'a>(
    prog: &'a dyn Program,
    slice: &'a [Event],
) -> impl Iterator<Item = Part> + 'a {
    slice
        .iter()
        .take_while(|r| !super::when::is(r))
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

/// Slot index of the object moved by `mv`, or `None` if no longer live.
pub(super) fn move_slot<G: EmitStore + ?Sized>(g: &mut G, mv: &Event) -> Option<usize> {
    if mv.cause == Cause::Create as u8 {
        Some(usize::from(ObjRef::from_u32(mv.a).slot))
    } else {
        store::resolve(g.regions().slots, ObjRef::from_u32(mv.a)).map(usize::from)
    }
}

/// The permanent in slot `si` entering under `mv` as it would exist on the battlefield (CR 614.12); with
/// `printed` (wrong engines only) as the face it enters with, whatever changes it there.
pub(super) fn as_it_enters<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    staged: &[Event],
    (si, mv): (usize, &Event),
    printed: bool,
) -> Result<Option<super::grant::Entering>, ReplError>
where
    G::Derived: Buffer,
{
    let down = (mv.cause != Cause::Create as u8)
        .then(|| super::face_down_profile(staged, mv))
        .flatten();
    let Some(mut ent) = super::grant::entering_info(g, pcx.prog, staged, si, mv, down) else {
        return Ok(None);
    };
    if !printed
        && let Some((p, _)) = super::remove_all::project(g, d, pcx, ent.target(si), (mv, staged))?
    {
        ent.project(p);
    }
    Ok(Some(ent))
}
