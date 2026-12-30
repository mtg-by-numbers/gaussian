//! The control-only emit (03 "Control-only emit"; P5 (a)): [`emit_control`]
//! folds the six [`CONTROL_KINDS`] without [`emit`]'s dispatch and
//! bookkeeping, over a `Regions` the compiler can keep to the fields the
//! frame folds read.

use super::super::patch::any_live;
use super::super::sets::REPLACE_KIND;
use super::*;

/// The six control bookkeeping kinds: frame writes and the decision record
/// (04 "Writes to frames", D7). They never sweep a set tail, touch no slot,
/// and write no facet any view reads but `CONTROL` (and the seats a
/// decision or priority names).
pub const CONTROL_KINDS: u128 = K::FrameSet.mask()
    | K::SetDecision.mask()
    | K::ChoiceMade.mask()
    | K::PriorityTo.mask()
    | K::FramePush.mask()
    | K::FramePop.mask();

// None of `CONTROL_KINDS` writes a facet any view reads, so `emit_control`
// never needs to clear `FRESH_WORD` (`dr.bump_only` equals `dr.bump`).
const _: () = assert!(
    (K::FrameSet.writes()
        | K::SetDecision.writes()
        | K::ChoiceMade.writes()
        | K::PriorityTo.writes()
        | K::FramePush.writes()
        | K::FramePop.writes())
        & super::derived::ANY_READ
        == 0
);

/// [`emit`] for a [`CONTROL_KINDS`] event (03 "Control-only emit"; P5 (a)):
/// the kind's own fold, then the same generation bumps, seat dirty bits and
/// `Full` row as [`emit`], skipping the fold dispatch, the set-tail sweep
/// test and the slot, controlled and library bookkeeping, which these kinds
/// never touch. Any other kind goes to [`emit`]. Store, `derived`, journal
/// and log bytes are those of [`emit`] (`emit_control_equals_emit`).
///
/// The kind byte is compared with the six ordinals directly (no
/// `EventKind` decode), and each arm knows its kind's write-set as a
/// constant, so the generation bump is one add. `FrameSet` and
/// `ChoiceMade` journal at most one record (a width of 8 bytes or less,
/// under one `CHUNK`) and a refused push writes nothing (`push_data`
/// reserves before it writes), so a refused fold of theirs leaves the mark
/// buffer's head where it was: they skip the head read and the truncate.
/// `SetDecision` journals nothing (the control header is never journalled).
///
/// A `FrameSet` (over half of all rows) that journals nothing is folded
/// here, inlined at the call: [`frame_set_bare`]. Every other row,
/// and a `FrameSet` it declines, goes to the out-of-line body.
#[inline(always)]
pub fn emit_control<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ev: &Event,
    payload: &[u16],
) -> Result<ObjRef, EmitError> {
    if ev.kind == K::FrameSet as u8 && frame_set_bare(g, ev) {
        d.regions().bump_only(facet::CONTROL);
        if J::RECORDS_EVENTS {
            // `FrameSet` stages no payload (`staged::stages`).
            log.append(ev);
        }
        return Ok(ObjRef::NONE);
    }
    emit_control_body::<J, L, G>(g, d, log, ev, payload)
}

// `emit_control`'s inlined `FrameSet` appends its row without staging.
const _: () = assert!(super::super::staged::STAGED_KINDS & K::FrameSet.mask() == 0);

/// `fold_frame_set` when its operands are good and `save_frames` saves
/// nothing (no mark or savepoint open, or a write at or above the newest
/// one's line): the fold is then the bounds test and the byte write.
/// Returns whether it wrote; `false` writes nothing and leaves the row to
/// [`emit_control_body`] (a write to save first, a bad operand).
#[inline(always)]
fn frame_set_bare<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    let r = g.regions();
    let c = ev.c();
    let off = (c & 0xffff) as usize;
    let w = 1usize << ((c >> 16) & 3);
    if off + w > r.control.used as usize || c >> 18 != 0 {
        return false;
    }
    // Under a mark or savepoint, a write at or above the newest one's line
    // saves nothing either (`save_frames` saves only below it).
    if r.mb.is_open() && off < r.mark_used() {
        return false;
    }
    let v = (ev.b as u64 | (ev.a as u64) << 32).to_le_bytes();
    let Some(dst) = r.frames.get_mut(off..off + w) else {
        return false;
    };
    super::write_frame_bytes(dst, v);
    true
}

/// Runs a control fold that may push undo records, truncating back on failure
/// without loading `head` or inlining `truncate_to` when no mark is open.
#[inline(always)]
fn with_rollback<B: MarkOps, T>(
    r: &mut Regions<'_, B>,
    f: impl FnOnce(&mut Regions<'_, B>) -> Result<T, EmitError>,
) -> Result<T, EmitError> {
    let open = r.mb.is_open();
    let head = if open { r.mb.head() } else { 0 };
    let res = f(r);
    if res.is_err() && open {
        r.mb.truncate_to(head);
    }
    res
}

/// [`emit_control`]'s body: every control kind, out of line.
#[inline(never)]
fn emit_control_body<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ev: &Event,
    payload: &[u16],
) -> Result<ObjRef, EmitError> {
    const FRAME_SET: u8 = K::FrameSet as u8;
    const CHOICE_MADE: u8 = K::ChoiceMade as u8;
    const SET_DECISION: u8 = K::SetDecision as u8;
    const FRAME_PUSH: u8 = K::FramePush as u8;
    const FRAME_POP: u8 = K::FramePop as u8;
    const PRIORITY_TO: u8 = K::PriorityTo as u8;
    // The frame kinds fold through a `Regions` no call outside this function
    // sees (every fold and helper they reach is inlined), so the compiler
    // keeps only the fields they read instead of writing all forty to the
    // stack at every control event. `PriorityTo`'s header save is not
    // inlined: it folds out of line, over its own `Regions`.
    let (kind, seats) = match ev.kind {
        FRAME_SET => {
            g.regions().fold_frame_set(ev)?;
            (K::FrameSet, 0)
        }
        CHOICE_MADE => {
            g.regions().fold_choice_made(ev)?;
            (K::ChoiceMade, 0)
        }
        SET_DECISION => (K::SetDecision, g.regions().fold_set_decision(ev)?.1.seats),
        // A waiting replacement falls to `emit` in a game with copies, whose patches its frame holds.
        FRAME_PUSH if ev.c() as u8 != REPLACE_KIND || !patches_live(g) => {
            with_rollback(&mut g.regions(), |r| {
                r.fold_frame_push::<false>(ev, payload)
            })?;
            (K::FramePush, 0)
        }
        // A frame holding set images falls to `emit`, and so does a waiting replacement as above.
        FRAME_POP
            if !g.regions().pop_holds_images()
                && !(g.regions().top_is_replace() && patches_live(g)) =>
        {
            with_rollback(&mut g.regions(), |r| r.fold_frame_pop::<false>(ev))?;
            (K::FramePop, 0)
        }
        PRIORITY_TO => (K::PriorityTo, fold_priority_to(g, ev)?.1.seats),
        _ => return emit::<J, L, G>(g, d, log, ev, payload),
    };
    let mut dr = d.regions();
    if seats == 0 && kind != K::PriorityTo {
        // Only `SetDecision` and `PriorityTo` touch a seat, and every kind
        // but `PriorityTo` writes `CONTROL` alone (03 catalogue; asserted below).
        dr.bump_only(facet::CONTROL);
    } else {
        finish_seats(&mut dr, kind.writes(), seats);
    }
    if J::RECORDS_EVENTS {
        // Only a `FramePush` with a body stages a payload here (#476).
        if super::super::staged::stages(kind, ev)
            && let Some(s) = log.staged()
        {
            super::super::staged::stage(s, &g.regions(), kind, ev, payload, None);
        }
        log.append(ev);
    }
    Ok(ObjRef::NONE)
}

// The five kinds `emit_control` bumps as `CONTROL` alone write exactly that.
const _: () = assert!(
    K::FrameSet.writes() == facet::CONTROL
        && K::ChoiceMade.writes() == facet::CONTROL
        && K::SetDecision.writes() == facet::CONTROL
        && K::FramePush.writes() == facet::CONTROL
        && K::FramePop.writes() == facet::CONTROL
);

/// [`any_live`] of the store: a load and a compare for each word of the pool's free set, less than a call costs.
#[inline(always)]
fn patches_live<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    let r = g.regions();
    any_live(r.patches_free, r.patches.len())
}

/// [`emit_control`]'s bumps and seat dirty bits for a fold that touched
/// `seats`, as [`emit`] sets them.
#[inline(never)]
fn finish_seats(dr: &mut DerivedRegions<'_>, w: facet::FacetSet, mut seats: u16) {
    dr.bump_only(w);
    while seats != 0 {
        dr.set_dirty_seat(seats.trailing_zeros() as usize, w);
        seats &= seats - 1;
    }
}

/// [`emit_control`]'s `PriorityTo` fold, out of line: validates `seat`, pushes
/// at most one 1-byte header record (atomic on reserve), then writes priority.
#[inline(never)]
fn fold_priority_to<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
) -> Result<(ObjRef, Touched), EmitError> {
    g.regions().fold_priority_to(ev)
}
