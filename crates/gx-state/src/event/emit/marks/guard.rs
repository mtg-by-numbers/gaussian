//! An event batch's all-or-nothing guard, split out of `marks.rs` (the
//! file-size rule): a savepoint under the newest open mark, so the batch takes
//! no mark level, or, with no mark open, a mark of its own (03 "Savepoints").

use super::*;

/// An event batch's all-or-nothing guard (03 "Savepoints"): a savepoint
/// under the newest open mark, so the batch takes no mark level, or, with no
/// mark open, a mark of its own (records are kept only under a mark).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Guard {
    /// A mark opened for the batch.
    Mark(MarkHandle),
    /// A savepoint, with the control header and decision record and the
    /// `Full` journal mark as they stood when it was opened.
    Save {
        /// The buffer position.
        sp: Savepoint,
        /// The control header and decision record.
        state: MarkState,
        /// The `Full` log's mark (zero under the other modes).
        full: FullMark,
    },
}

/// Opens a batch guard ([`Guard`]): a savepoint when a mark is open, else a
/// mark ([`open_mark`]). Under `Full`, with a mark open, the savepoint's line
/// is logged as a `SaveLine` row (#437): while a savepoint is open a frame
/// write saves the bytes below the higher of the mark's `used` and the line
/// (03 "Savepoints"), so a replay must hold the same line to keep the same
/// records. The row follows the guard's `Full` mark, so undoing the guard
/// drops it with the writes.
pub fn guard<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &mut L,
) -> Result<Guard, CapacityExceeded> {
    let r = g.regions();
    let state = mark_state(r.control);
    // A savepoint under the newest mark, or a bare one with none open: no
    // mark level is taken either way (03 "Savepoints").
    let marked = J::RECORDS_EVENTS && r.mb.open_marks() > 0;
    let sp = r.mb.bare(state.used);
    let full = if J::RECORDS_EVENTS {
        log.mark()
    } else {
        FullMark::ZERO
    };
    if marked {
        rows::save_line::<J, L>(log, state.used);
    }
    Ok(Guard::Save { sp, state, full })
}

/// Commits a batch guard: closes its mark, or releases its savepoint (its
/// records stay with the enclosing mark). A released savepoint under a mark
/// logs a `SaveLine` row for the line it puts back ([`guard`]). The close is
/// the logged one ([`close_mark_logged`]): a batch's own mark is canonical
/// state, so its `MarkClose` row is what a `Full` replay follows.
pub fn commit_guard<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &mut L,
    guard: Guard,
) -> Result<(), MarkError> {
    match guard {
        Guard::Mark(h) => close_mark_logged::<J, L, G>(g, log, h),
        Guard::Save { sp, .. } => {
            let marked = J::RECORDS_EVENTS && g.regions().mb.open_marks() > 0;
            g.regions().mb.release(sp);
            if marked {
                rows::save_line::<J, L>(log, sp.prev_used);
            }
            Ok(())
        }
    }
}

/// Undoes a batch guard: [`rollback`] to its mark, or back to its
/// savepoint, restoring every store field written since it, the control
/// header and decision record, and under `Full` the log (D6, CR 734.1).
pub fn undo_guard<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    guard: Guard,
) -> Result<(), EmitError> {
    let (sp, state, full) = match guard {
        Guard::Mark(h) => return rollback::<J, L, G>(g, d, log, h, &mut [], &[]).map(|_| ()),
        Guard::Save { sp, state, full } => (sp, state, full),
    };
    let mark = |e| EmitError::Mark(MarkError::FullLog(e));
    if J::RECORDS_EVENTS {
        log.check(full).map_err(mark)?;
    }
    let (mut r, mut piles) = g.regions_piles();
    let mut dr = d.regions();
    let used_now = r.control.used as usize;
    let unpaid = super::super::unpaid::now(&r);
    let mut stub = ();
    let (facets, frames_hi) = {
        let (mb, mut rest) = regions::split_marks(&mut r, &mut stub);
        let mut t = Restore {
            r: &mut rest,
            d: &mut dr,
            piles: &mut piles,
            facets: 0,
            frames_hi: 0,
        };
        mb.rollback_to(sp, &mut t).map_err(EmitError::Mark)?;
        (t.facets, t.frames_hi)
    };
    // As a mark's rollback: bytes above the saved `used` were zero then.
    let hi = used_now.max(frames_hi).min(r.frames.len());
    let lo = (state.used as usize).min(hi);
    if let Some(x) = r.frames.get_mut(lo..hi) {
        x.fill(0);
    }
    restore_control(r.control, &state);
    let declared = if super::super::unpaid::now(&r) != unpaid {
        super::super::unpaid::mark(&r, &mut dr)
    } else {
        0
    };
    dr.bump(facets | facet::CONTROL | declared);
    if J::RECORDS_EVENTS {
        log.restore(full).map_err(mark)?;
    }
    Ok(())
}
