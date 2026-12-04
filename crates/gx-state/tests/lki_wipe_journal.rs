//! D-P1 (owner 12-02): the guard that keeps #391's saving. A hold that finds a
//! live LKI row changes only its `refs` byte, so the batch journals one 16 B
//! record for it (D17); only a row the batch took or freed journals its whole
//! 64 bytes, 72 B with the free word (03 "Undo marks"). Both counts are decoded
//! from the emitted journal over the sizing wipe (`trigger_wipe` at four seats,
//! `trigger_wipe4` at eight), never typed in, so a `lki_save` that goes back to
//! journaling whole rows for shared holds fails here.

gx_alloc::install!();

#[path = "wipe/mod.rs"]
mod wipe;

use gx_state::event::emit::{LKI, LKI_FREE, LKI_REFS};
use gx_state::journal::{CURSOR_BYTES, KEEP_BYTES, UndoRec, region};
use gx_state::store::d01_store_identity_zones::Lki;
use wipe::{LKI_REF, LKI_ROW, Wipe, n4, n8};

/// The byte of a row that holds `refs` (01's `lki.toml`: `old` 4 B,
/// `new_ref` 4 B, `from`, `to`, `bits_owner`, then `refs`).
const REFS_AT: usize = core::mem::offset_of!(Lki, refs);

/// A mark buffer's worth of journal, cursor and records.
const BUF: usize = n8::MARK_BYTES;

/// Rows one wipe can journal whole. The LKI table is `3 x S / 20` rows (192 at
/// eight seats), and a wipe takes one row an image; the bound is past that so
/// a journal with too many whole rows fails the guard's own assert, not this.
const ROWS: usize = 256;
/// Free-bit words the table has (`ROWS / 32`).
const WORDS: usize = ROWS / 32;

/// A wipe's journal, decoded from emitted `UndoRec` headers and classified:
/// what a shared hold cost, what each row taken or freed cost, and the rest.
struct Journal {
    /// One 16 B record a shared hold journalled (target `LKI_REFS`).
    records: usize,
    /// The rows journalled whole (target `LKI`).
    rows: [bool; ROWS],
    n_rows: usize,
    /// The free-bit words written (target `LKI_FREE`): one a row taken or freed.
    words: [bool; WORDS],
    n_words: usize,
    /// Every other record's bytes: moves, pending rows, spills, control.
    rest: usize,
    /// The journal's record bytes.
    total: usize,
}

/// Decodes `used` (the buffer's cursor and its records) into a [`Journal`].
fn decode(used: &[u8]) -> Journal {
    let head = u32::from_le_bytes([used[0], used[1], used[2], used[3]]) as usize;
    assert_eq!(
        head,
        used.len() - CURSOR_BYTES,
        "the cursor's head is the records' length"
    );
    let rec = &used[CURSOR_BYTES..];
    let mut j = Journal {
        records: 0,
        rows: [false; ROWS],
        n_rows: 0,
        words: [false; WORDS],
        n_words: 0,
        rest: 0,
        total: rec.len(),
    };
    let mut at = 0;
    while at < rec.len() {
        let r = &rec[at..];
        let (reg, len) = (r[0], r[1] as usize);
        let target = u16::from_le_bytes([r[2], r[3]]);
        let offset = u16::from_le_bytes([r[4], r[5]]) as usize;
        let size = UndoRec::SIZE
            + if reg == region::KEEP {
                KEEP_BYTES * len
            } else {
                len.next_multiple_of(8)
            };
        if reg == region::LKI && target == LKI {
            assert_eq!(size, LKI_ROW, "a whole row is 72 B, no more");
            assert_eq!(offset % Lki::SIZE, 0, "a whole row at offset {offset}");
            let row = offset / Lki::SIZE;
            assert!(row < ROWS, "row {row} is past the LKI table");
            j.rows[row] = true;
            j.n_rows += 1;
        } else if reg == region::LKI && target == LKI_REFS {
            assert_eq!(size, LKI_REF, "a shared hold is one byte, 16 B");
            assert_eq!(offset % Lki::SIZE, REFS_AT, "the `refs` byte at {offset}");
            j.records += 1;
        } else {
            if reg == region::LKI && target == LKI_FREE {
                assert_eq!(size, wipe::rec_bytes(4), "a free word is 16 B");
                j.words[(offset / 4) % WORDS] = true;
                j.n_words += 1;
            }
            j.rest += size;
        }
        at += size;
    }
    assert_eq!(at, rec.len(), "the records fill the head exactly");
    j
}

/// The guard: over one wipe, no `target::LKI` record for a row that the batch
/// neither took nor freed, and no shared hold costing more than its `refs` byte.
fn guard(what: &str, run: impl FnOnce(&mut [u8]) -> (Wipe, usize)) {
    let mut buf = [0u8; BUF];
    let ((used, rows, refs, _pends, _ceases, _shapes), n) = run(&mut buf);
    let j = decode(&buf[..n]);
    assert_eq!(j.total, used, "{what}: the journal's bytes");
    assert!(
        rows > 0 && refs > 0,
        "{what}: the wipe journals LKI rows and shared holds"
    );
    // Every shared hold journals one `refs` byte, and every row the batch took
    // or freed journals its whole self: one record each, no more, no fewer.
    assert_eq!(
        j.records, refs,
        "{what}: {} `refs` records for {refs} shared holds",
        j.records
    );
    assert_eq!(
        j.n_rows, rows,
        "{what}: {} whole rows for {rows} rows taken",
        j.n_rows
    );
    // A row journalled whole must be a row this batch took or freed: its
    // free-bit word is written in the batch, and there is one whole row per
    // such write (a shared hold writes no free bit, D17).
    let mut taken = Vec::new();
    for row in 0..ROWS {
        if j.rows[row] {
            assert!(
                j.words[row / 32],
                "{what}: row {row} is journalled whole with no free-bit write"
            );
            taken.push(row);
        }
    }
    assert_eq!(
        j.n_rows, j.n_words,
        "{what}: a whole row was journalled without a take or a free (rows {taken:?})"
    );
    // The price: at most 16 B a shared hold, 72 B a row taken or freed, and
    // every other record at its own measure.
    assert!(
        used <= j.records * LKI_REF + j.n_rows * LKI_ROW + j.rest,
        "{what}: {used} B of journal for {} shared holds and {} rows",
        j.records,
        j.n_rows
    );
}

/// #391, D-P1: the four-seat wipe journals 40 rows taken and 264 shared holds,
/// and every shared hold costs the one `refs` byte rather than the whole row.
#[test]
fn the_four_seat_wipe_journals_shared_holds_at_one_byte() {
    guard("trigger_wipe@4", n4::measured_wipe_journal);
}

/// The same wipe at eight seats: 80 rows taken and 528 shared holds.
#[test]
fn the_eight_seat_wipe_journals_shared_holds_at_one_byte() {
    guard("trigger_wipe4@8", n8::measured_wipe_journal);
}
