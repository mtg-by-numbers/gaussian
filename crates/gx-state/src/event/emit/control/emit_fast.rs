//! The control-only emit (03 "Control-only emit"; P5 (a)): [`emit_control`]
//! folds the six [`CONTROL_KINDS`] without [`emit`]'s dispatch and
//! bookkeeping, over a `Regions` the compiler can keep to the fields the
//! frame folds read.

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
#[inline]
pub fn emit_control<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ev: &Event,
    payload: &[u16],
) -> Result<ObjRef, EmitError> {
    let Some(kind) = ev.event_kind().filter(|k| CONTROL_KINDS & k.mask() != 0) else {
        return emit::<J, L, G>(g, d, log, ev, payload);
    };
    // The frame kinds fold through a `Regions` no call outside this function
    // sees (every fold and helper they reach is inlined), so the compiler
    // keeps only the four fields they read instead of writing all forty to
    // the stack at every control event. `PriorityTo`'s header save is not
    // inlined: it folds out of line, over its own `Regions`.
    let res = if kind == K::PriorityTo {
        fold_priority_to(g, ev)
    } else {
        let mut r = g.regions();
        let head = r.mb.head();
        let res = match kind {
            K::FrameSet => r.fold_frame_set(ev),
            K::ChoiceMade => r.fold_choice_made(ev),
            K::SetDecision => r.fold_set_decision(ev),
            K::FramePush => r.fold_frame_push(ev, payload),
            _ => r.fold_frame_pop(ev),
        };
        if res.is_err() {
            r.mb.truncate_to(head);
        }
        res
    };
    let t = res?.1;
    let w = ev.write_set();
    let mut dr = d.regions();
    dr.bump_only(w);
    let mut seats = t.seats;
    while seats != 0 {
        dr.set_dirty_seat(seats.trailing_zeros() as usize, w);
        seats &= seats - 1;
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

/// [`emit_control`]'s `PriorityTo` fold, out of line: its header save reads
/// the whole header image, so it gets a `Regions` of its own. A refused fold
/// truncates the mark buffer back, as [`emit_control`] does for the others.
#[inline(never)]
fn fold_priority_to<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
) -> Result<(ObjRef, Touched), EmitError> {
    let mut r = g.regions();
    let head = r.mb.head();
    let res = r.fold_priority_to(ev);
    if res.is_err() {
        r.mb.truncate_to(head);
    }
    res
}
