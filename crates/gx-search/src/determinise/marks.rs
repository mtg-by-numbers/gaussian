//! The undo records a root holds open: refused when one holds a hidden
//! slot's earlier identity (12 "Redact": a mark section's saved bytes).

use super::{Redeal, Refused, St};
use gx_state::event::EmitStore;
use gx_state::event::bytes::slot_at;
use gx_state::journal::{CURSOR_BYTES, KEEP_BYTES, UndoRec, pool, region};

/// The byte ranges of the identity unit inside a slot's 64 bytes.
const IDENTITY: [(usize, usize); 5] = [
    (slot_at::CARD, 2),
    (slot_at::FACE, 1),
    (slot_at::BASE, 4),
    (slot_at::ORIGIN, 2),
    (slot_at::CMDR, 1),
];

/// One record of the section: its header and the prior bytes a rollback
/// would restore (`None` for keep and `Full` records), and its size; `None`
/// when the record is not whole inside `rec`, which a rollback refuses as
/// corrupt (`MarkBuffer::record_size`).
fn record(rec: &[u8], at: usize) -> Option<(UndoRec, Option<&[u8]>, usize)> {
    let h = rec.get(at..at.checked_add(UndoRec::SIZE)?)?;
    let hd = UndoRec {
        region: h[0],
        len: h[1],
        target: u16::from_le_bytes([h[2], h[3]]),
        offset: u16::from_le_bytes([h[4], h[5]]),
        event: u16::from_le_bytes([h[6], h[7]]),
    };
    let len = usize::from(hd.len);
    let body = if hd.region == region::KEEP {
        KEEP_BYTES * len
    } else {
        (len + 7) & !7
    };
    let size = UndoRec::SIZE + body;
    if hd.region > region::LAST || at + size > rec.len() {
        return None;
    }
    let p = at + UndoRec::SIZE;
    let prior = if region::is_data(hd.region) {
        Some(rec.get(p..p + len)?)
    } else {
        None
    };
    Some((hd, prior, size))
}

impl Redeal {
    /// Reads the root's open undo records in place and refuses when a record
    /// saved a byte of the identity unit of a slot hidden from `seat`, or a
    /// linked-ability record whose owner is hidden (whatever its saved value,
    /// which is never read): the records a rollback to the section's start
    /// would restore. The answer reads record headers and link owners only,
    /// so it is a function of what the seat may know. An unreadable
    /// record section is refused too, as that rollback refuses it. The mark
    /// section itself is left alone: a world may roll back a guard savepoint
    /// the root holds open. No open records is `Ok`.
    ///
    /// Cost: one forward walk of the records, nothing copied (a rollback
    /// restores every record whatever the order, so the order of the walk
    /// does not change the answer).
    pub fn check_marks(&mut self, g: &mut St, seat: u8) -> Result<(), Refused> {
        let r = g.regions();
        if r.mb.head() == 0 || !r.mb.is_open() {
            return Ok(());
        }
        let n = r.n;
        let slots = &*r.slots;
        let hidden_slot = |i: usize| slots.get(i).is_some_and(|s| self.deals(s, seat, n));
        let rec = r.mb.used_bytes().get(CURSOR_BYTES..).unwrap_or(&[]);
        let mut at = 0;
        while at < rec.len() {
            let Some((hd, prior, size)) = record(rec, at) else {
                return Err(Refused::MarkHoldsHidden);
            };
            at += size;
            let Some(prior) = prior else {
                continue;
            };
            let (off, len) = (usize::from(hd.offset), prior.len());
            let hit = match hd.region {
                region::SLOT => {
                    hidden_slot(usize::from(hd.target))
                        && IDENTITY
                            .iter()
                            .any(|&(at, w)| off < at + w && at < off + len)
                }
                region::POOLS if hd.target == pool::LINKS => {
                    // owner u32 at 0, link u16 at 4, value u16 at 6. The
                    // owner is structure the seat sees (redact keeps it); the
                    // saved value is a hidden owner's, so it is never read:
                    // the refusal is a function of what the seat may know.
                    let owner = prior
                        .get(..2)
                        .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])));
                    owner != 0 && hidden_slot(owner)
                }
                _ => false,
            };
            if hit {
                return Err(Refused::MarkHoldsHidden);
            }
        }
        Ok(())
    }
}
