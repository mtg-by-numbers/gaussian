//! The undo records a root holds open: refused when one holds a hidden
//! slot's earlier identity (12 "Redact": a mark section's saved bytes).

use super::{Redeal, Refused, St};
use gx_state::event::EmitStore;
use gx_state::event::bytes::slot_at;
use gx_state::journal::{Savepoint, UndoRec, pool, region};
use gx_view::seat_view;

/// The byte ranges of the identity unit inside a slot's 64 bytes.
const IDENTITY: [(usize, usize); 5] = [
    (slot_at::CARD, 2),
    (slot_at::FACE, 1),
    (slot_at::BASE, 4),
    (slot_at::ORIGIN, 2),
    (slot_at::CMDR, 1),
];

impl Redeal {
    /// Walks a copy of the root's undo records (the copy is rolled back to
    /// its start through a target that only looks) and refuses when a record
    /// saved a byte of the identity unit of a slot hidden from `seat`, or the
    /// prior value of a linked-ability record whose owner is hidden. An
    /// unreadable record section is refused too. The mark section itself is
    /// left alone: a world may roll back a guard savepoint the root holds
    /// open. No open records is `Ok`.
    pub fn check_marks(&mut self, g: &mut St, seat: u8) -> Result<(), Refused> {
        let r = g.regions();
        if r.mb.head() == 0 || !r.mb.is_open() {
            return Ok(());
        }
        let n = r.n;
        self.marks.fork_from(&*r.mb);
        let slots = &*r.slots;
        let hidden_slot = |i: usize| slots.get(i).is_some_and(|s| seat_view::hidden(s, seat, n));
        let mut hit = false;
        let mut look = |rec: &UndoRec, prior: &[u8]| -> bool {
            let (off, len) = (usize::from(rec.offset), prior.len());
            match rec.region {
                region::SLOT => {
                    hit |= hidden_slot(usize::from(rec.target))
                        && IDENTITY
                            .iter()
                            .any(|&(at, w)| off < at + w && at < off + len);
                }
                region::POOLS if rec.target == pool::LINKS => {
                    // owner u32 at 0, link u16 at 4, value u16 at 6.
                    let owner = prior
                        .get(..2)
                        .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])));
                    let value = prior.get(6..8).is_some_and(|b| b != [0, 0]);
                    hit |= value && hidden_slot(owner);
                }
                _ => {}
            }
            true
        };
        let sp = Savepoint {
            head: 0,
            prev_used: 0,
            used: 0,
            marks: 0,
            bare: false,
        };
        if self.marks.rollback_to(sp, &mut look).is_err() || hit {
            return Err(Refused::MarkHoldsHidden);
        }
        Ok(())
    }
}
