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

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::ce;
use gx_view::ce::part::{Part, Program};
use gx_view::derive::{Buffer, PullCx, Source};

use crate::replace::{ReplError, Rows};

/// The flag of a `CeAdd` row whose `b` names the parts its object enters with.
const ENTERS: u8 = 4;

/// Bit 24 of `b` on an `ENTERS` `CeAdd` row: the effect applies only when the
/// entering permanent is a creature as it enters (CR 608.2c, 611.2e, 614.12).
const IF_CREATURE: u32 = 1 << 24;

/// The record row `ev` marked as one of an object that enters with the parts from `(routine, part)`,
/// guarded by "if it's a creature" when `if_creature` is true.
pub(crate) fn row(ev: Event, (routine, part): (u16, u8), if_creature: bool) -> Event {
    let b = u32::from(routine) | u32::from(part) << 16 | if if_creature { IF_CREATURE } else { 0 };
    ev.with_b(b).with_flags(ev.flags() | ENTERS)
}

/// Whether `r`, a `CeAdd` row, is such a one.
#[inline]
pub(super) fn is(r: &Event) -> bool {
    r.flags() & ENTERS != 0
}

/// Whether `r`, a `CeAdd` row, waits for an "if it's a creature" entry check.
#[inline]
pub(super) fn is_if_creature(r: &Event) -> bool {
    is(r) && r.b & IF_CREATURE != 0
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
        .filter(|r| r.kind == K::CeAdd as u8 && is(r) && !is_if_creature(r))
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

/// Evaluates each staged `IF_CREATURE` entering `CeAdd` row against the permanent as it enters
/// (CR 608.2c, 611.2e, 614.12, 205.3d): keeps it (clearing `IF_CREATURE`) if the entering permanent
/// is a creature, otherwise drops it so the effect is never created.
#[inline]
pub(super) fn filter_conditional<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if !rows
        .rows()
        .iter()
        .any(|r| r.kind == K::CeAdd as u8 && is_if_creature(r))
    {
        return Ok(());
    }
    filter_conditional_slow(g, d, pcx, rows)
}

/// End of the rows following a move at `start`, and whether any is a conditional `CeAdd`.
fn cond_span(rows: &[Event], start: usize) -> (usize, bool) {
    let rest = rows.get(start..).unwrap_or(&[]);
    let len = rest
        .iter()
        .position(|r| r.kind == K::ZoneMove as u8)
        .unwrap_or(rest.len());
    let has = rest
        .get(..len)
        .unwrap_or(&[])
        .iter()
        .any(|r| r.kind == K::CeAdd as u8 && is_if_creature(r));
    (start + len, has)
}

/// Keeps (`keep`: clears `IF_CREATURE`) or drops every conditional `CeAdd` from `start` up to the
/// next `ZoneMove`, returning the row index after the span.
fn settle_span(rows: &mut Rows<'_>, start: usize, keep: bool) -> usize {
    let mut k = start;
    while k < rows.n {
        let Some(&r) = rows.ev.get(k) else {
            break;
        };
        if r.kind == K::ZoneMove as u8 {
            break;
        }
        if r.kind != K::CeAdd as u8 || !is_if_creature(&r) {
            k += 1;
            continue;
        }
        if keep {
            if let Some(slot) = rows.ev.get_mut(k) {
                *slot = slot.with_b(slot.b & !IF_CREATURE);
            }
            k += 1;
        } else {
            rows.remove(k);
        }
    }
    k
}

/// Slot index of the object moved by `mv`, or `None` if no longer live.
fn move_slot<G: EmitStore + ?Sized>(g: &mut G, mv: &Event) -> Option<usize> {
    if mv.cause == Cause::Create as u8 {
        Some(usize::from(ObjRef::from_u32(mv.a).slot))
    } else {
        store::resolve(g.regions().slots, ObjRef::from_u32(mv.a)).map(usize::from)
    }
}

#[cold]
#[inline(never)]
fn filter_conditional_slow<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let bf = zone::battlefield(g.regions().n);
    let mut i = 0;
    while i < rows.n {
        let Some(&mv) = rows.ev.get(i) else {
            break;
        };
        if mv.kind != K::ZoneMove as u8 || zone::unpack_dest(mv.c()).0 != bf {
            i += 1;
            continue;
        }
        let (end, has_cond) = cond_span(rows.rows(), i + 1);
        if !has_cond {
            i = end;
            continue;
        }
        let keep = match move_slot(g, &mv) {
            Some(si) => enters_as_creature(g, d, pcx, rows.rows(), si, &mv)?,
            None => false,
        };
        i = settle_span(rows, i + 1, keep);
    }
    Ok(())
}

/// Whether the permanent in slot `si` entering under `mv` is a creature as it enters (CR 614.12).
fn enters_as_creature<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    staged: &[Event],
    si: usize,
    mv: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let down = (mv.cause != Cause::Create as u8)
        .then(|| super::face_down_profile(staged, mv))
        .flatten();
    let Some(mut ent) = super::grant::entering_info(g, pcx.prog, staged, si, mv, down) else {
        return Ok(false);
    };
    if !gx_state::mutant::on("entering-if-creature-reads-printed")
        && let Some((p, _)) = super::remove_all::project(g, d, pcx, ent.target(si), (mv, staged))?
    {
        ent.project(p);
    }
    Ok(ent.is_creature())
}
