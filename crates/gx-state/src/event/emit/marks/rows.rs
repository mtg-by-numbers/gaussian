//! The rows a replay of an undo mark needs (#437; 03 "Undo marks",
//! "Savepoints"): `MarkOpen` when a mark opens, `MarkClose` when it closes,
//! and `SaveLine` when a guard's savepoint moves the line below which frame
//! writes are journalled. All three are `Full`-only, so `NoJournal` and
//! `Undo` (search) pay nothing for them.

use super::*;

/// [`open_mark`], then under `Full` a `MarkOpen` row (#437), so a replay of
/// the log holds the same open mark: the mark is canonical state (12). The
/// row follows the mark's [`FullMark`](journal::FullMark), so a rollback to
/// this mark drops it with the mark. Batch 0, as the frame rows: it opens no
/// batch. `a` is the number of marks open after it opens. Under `NoJournal`
/// and `Undo` nothing is logged (a constant branch).
pub fn open_mark_logged<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &mut L,
) -> Result<MarkHandle, CapacityExceeded> {
    let h = open_mark_inner::<J, L, G>(g, log)?;
    if J::RECORDS_EVENTS {
        let open = g.regions().mb.open_marks() as u32;
        log.append(&Event::new(K::MarkOpen, 0).with_a(open));
    }
    Ok(h)
}

/// [`close_mark`], then under `Full` a `MarkClose` row (#437). The row is
/// logged after the buffer's close succeeded, so a refused close leaves
/// none. `a` is the number of marks open before it closes.
pub fn close_mark_logged<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &mut L,
    h: MarkHandle,
) -> Result<(), MarkError> {
    // The constant branch first: under `NoJournal` and `Undo` this is
    // [`close_mark`] and nothing else.
    if !J::RECORDS_EVENTS {
        return if J::MODE == crate::journal::Mode::Undo {
            g.regions().mb.close_game(h)
        } else {
            close_mark(g, h)
        };
    }
    let r = g.regions();
    let open = r.mb.open_marks() as u32;
    r.mb.close(h)?;
    log.append(&Event::new(K::MarkClose, 0).with_a(open));
    Ok(())
}

/// Logs a `SaveLine` row for `line`, the savepoint line after the change
/// (03 "Savepoints"): `a` is the line, and zero means no savepoint is open.
pub(super) fn save_line<J: Journal, L: FullLog + ?Sized>(log: &mut L, line: u16) {
    if J::RECORDS_EVENTS {
        log.append(&Event::new(K::SaveLine, 0).with_a(u32::from(line)));
    }
}
