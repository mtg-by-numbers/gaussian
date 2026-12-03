//! Replay of the undo mark's open and close and of the savepoint line (#437;
//! 03 "Undo marks", "Savepoints"; 12 "Replication"). `MarkOpen`,
//! `MarkClose` and `SaveLine` are logged under `Full` only and `emit` does
//! not fold them ([`EmitError::Unsupported`] under every journal): replay
//! runs the store half of the live `open_mark_logged`/`close_mark_logged`
//! and of `guard`/`commit_guard` instead, so a record whose last rows sit
//! under an open mark replays to a store holding the same mark and the same
//! savepoint line, and journals the same bytes.

use super::{ReplayError, ReplayStore};
use gx_state::event::{EmitError, Event, EventKind, close_mark, open_mark};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, MarkOps};

/// The log the reopened mark reads its [`FullMark`] from: the one the live
/// log handed the mark when it opened.
struct Reopen(FullMark);

impl FullLog for Reopen {
    fn append(&mut self, _ev: &Event) {}
    fn mark(&self) -> FullMark {
        self.0
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// Whether `row` is a mark row ([`mark_row`] replays it, not `emit`).
pub(super) fn is_mark_row(row: &Event) -> bool {
    matches!(
        row.event_kind(),
        Some(EventKind::MarkOpen | EventKind::MarkClose | EventKind::SaveLine)
    )
}

/// Replays a `MarkOpen`, `MarkClose` or `SaveLine` row at log position
/// `tail` (the rows before it), with `hash` the chain hash before it.
///
/// A `MarkOpen` opens a mark whose `Full` journal mark is the pair the live
/// log's `mark()` returned when the mark opened: its tail was this row's
/// position and its hash the hash before this row. A `MarkClose` closes the
/// newest mark. A `SaveLine` puts the savepoint line to `a`: a guard opened
/// (`a` a control-stack `used`) or released (`a` the enclosing line, zero for
/// none) a savepoint under the mark, and the line decides which frame writes
/// are journalled, so the records that follow match the live game's. Replay
/// never rolls back, so it holds the line and not the stack.
///
/// A row must be the bare row the live game logs (batch 0, the operands
/// above, nothing else), or it is [`ReplayError::BadRow`]. Returns the row as
/// logged.
pub(super) fn mark_row<St: ReplayStore>(
    st: &mut St,
    index: u32,
    tail: u64,
    hash: u64,
    row: &Event,
) -> Result<Event, ReplayError> {
    let bad = ReplayError::BadRow { index };
    let emit_err = |err| ReplayError::Emit { index, err };
    let kind = row.event_kind().ok_or(bad)?;
    if *row != Event::new(kind, 0).with_a(row.a) {
        return Err(bad);
    }
    match kind {
        EventKind::MarkOpen => {
            let at = Reopen(FullMark {
                ring_tail: tail,
                chain_hash: hash,
            });
            open_mark::<Full, Reopen, St>(st, &at).map_err(|e| emit_err(EmitError::Capacity(e)))?;
            if st.regions().mb.open_marks() as u32 != row.a {
                return Err(bad);
            }
        }
        EventKind::MarkClose => {
            let r = st.regions();
            if r.mb.open_marks() as u32 != row.a {
                return Err(bad);
            }
            let h = r.mb.newest().ok_or(bad)?;
            close_mark(st, h).map_err(|e| emit_err(EmitError::Mark(e)))?;
        }
        EventKind::SaveLine => {
            // A line needs an open mark: without one the live game logs none,
            // and the line is a `u16` control-stack offset. Opening a
            // savepoint at the recorded line sets the cursor byte to it and
            // is all a replay needs: it never rolls back, so the stack a
            // live game keeps on its own frames is not needed.
            let r = st.regions();
            if r.mb.open_marks() == 0 || row.a > u32::from(u16::MAX) {
                return Err(bad);
            }
            if r.mb.savepoint(row.a as u16).is_none() {
                return Err(bad);
            }
        }
        _ => return Err(bad),
    }
    Ok(*row)
}
