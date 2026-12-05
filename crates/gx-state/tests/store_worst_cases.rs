//! The bookkeeping worst cases that size the undo mark buffer (01 "Bookkeeping
//! worst cases", 03 "Undo marks"; D6, D17): each measured transition runs under
//! one `Undo` mark, its journal bytes are pinned to the ledger's arithmetic, and
//! rollback gives the store byte-equal to the one at the mark. The setup lives
//! in `tests/wipe` (the four-seat and the eight-seat store, each holding its own
//! seat count's worst case), because `lki_wipe_journal.rs` reads the same wipe.

gx_alloc::install!();

#[path = "wipe/mod.rs"]
mod wipe;

use gx_state::journal::{MARK_BUFFER_BYTES, MarkBuffer};
use gx_state::store::{UNDO_MOVE as MOVE, undo_control};
use wipe::{FULL_MARKS, LKI_REF, LKI_ROW, RESHUFFLE_SEAT, SPELL, n4, n8};

#[test]
fn record_costs_are_the_ledgers() {
    assert_eq!(RESHUFFLE_SEAT, 10_288);
    assert_eq!(undo_control(n4::S), 4_032);
    assert_eq!(undo_control(n8::S), 7_992);
    assert_eq!(MarkBuffer::<MARK_BUFFER_BYTES>::CAPACITY, 45_496);
    assert_eq!(n4::MARK_BYTES, MARK_BUFFER_BYTES);
    assert_eq!(n8::MARK_BYTES, 90_624);
    assert_eq!(n4::MARK_BYTES % 64, 0);
    assert_eq!(n8::MARK_BYTES % 64, 0);
    assert_eq!(n4::capacity(), 45_496);
    assert_eq!(n8::capacity(), 90_616);
}

/// Four seats: 4 x 10,288 = 41,152 B under one mark, which leaves 4,344 B for
/// the spell's move and LKI (192 B), the control stack below the mark
/// (4,032 B), four `Full` marks (96 B) and 24 B of rounding.
#[test]
fn mass_reshuffle_fits_one_undo_mark() {
    assert_eq!(n4::mass_reshuffle(), 41_152);
    assert_eq!(n4::capacity() - 41_152, 192 + 4_032 + 96 + 24);
}

/// Eight seats hold their own worst case: 8 x 10,288 = 82,304 B under one
/// mark, past the u16 cursor's 65,535, plus 192 + 7,992 + 96 B (D17).
#[test]
fn eight_seats_hold_their_mass_reshuffle() {
    assert_eq!(n8::mass_reshuffle(), 82_304);
    assert_eq!(n8::capacity() - 82_304, 192 + 7_992 + 96 + 32);
}

/// A board wipe of 40 permanents at four seats journals 40 moves; at eight
/// seats 80. The wipe's byte total is the measured one below.
#[test]
fn board_wipe_moves_fit_one_undo_mark() {
    assert_eq!(n4::board_wipe(), 40 * MOVE);
    assert_eq!(n8::board_wipe(), 80 * MOVE);
}

/// `n` with thousands separators, as the ledger prints it.
fn grouped(n: usize) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The ledger (01 "Bookkeeping worst cases") states what the wipe measures:
/// the per-record costs in its paragraph and the totals (records plus the
/// control stack) in the "board wipe under one mark" row.
#[test]
fn ledger_states_the_measured_wipe() {
    let doc = include_str!("../../../docs/hld/01-store-identity-zones.md");
    let (used4, _, _, _, _, shapes) = n4::measured_wipe();
    let (used8, ..) = n8::measured_wipe();
    let para = doc
        .split("<a id=\"bookkeeping-worst-cases\">")
        .nth(1)
        .and_then(|t| t.split("<details>").next())
        .expect("the worst-cases paragraph");
    let flat = para.split_whitespace().collect::<Vec<_>>().join(" ");
    for cost in [shapes[0][0], shapes[1][0], LKI_REF, LKI_ROW] {
        assert!(
            flat.contains(&format!("{cost} B")),
            "paragraph lacks {cost} B"
        );
    }
    for (n, s) in [(n4::S, "four seats"), (n8::S, "eight")] {
        let stack = format!("{} B at {s}", grouped(undo_control(n)));
        assert!(flat.contains(&stack), "paragraph lacks {stack}");
    }
    let buf = doc
        .lines()
        .find(|l| l.starts_with("| undo mark buffer | 10,288 B"))
        .expect("the buffer row");
    let sums = |n: usize| grouped(n * RESHUFFLE_SEAT + SPELL + undo_control(n * 160) + FULL_MARKS);
    assert!(
        buf.contains(&format!("{} B and {} B", sums(4), sums(8))),
        "{buf}"
    );
    let row = doc
        .lines()
        .find(|l| l.starts_with("| board wipe under one mark"))
        .expect("the wipe row");
    let (t4, t8) = (used4 + undo_control(n4::S), used8 + undo_control(n8::S));
    assert!(
        row.contains(&format!("| {} B | {} B |", grouped(t4), grouped(t8))),
        "{row}"
    );
    for n in [grouped(used4), grouped(used8), grouped(n4::capacity() - t4)] {
        assert!(doc.contains(&n), "ledger lacks {n}");
    }
}

/// REVIEW-main-c078104 F36: the wipe measured from emitted events, with the
/// hold that only raises `refs` at one byte (#391). A `TriggerPend` row
/// journals 64 B with one image and 80 B with two (the record, its free word
/// and one `refs` byte for each image row it takes a reference on); the first
/// holder of an image adds 16 B for the free word and takes the whole row
/// (80 B since #1994 widened it to 72 B) instead of a reference. The ledger's stated 80 B a pending row and
/// 88 B an LKI write were arithmetic from before those folds landed.
/// Measured, the four-seat wipe is 21,984 B plus the spell (192 B), the
/// control stack (4,032 B) and four `Full` marks (96 B) = 26,304 B under the
/// 45,496 B buffer (19,192 B headroom; the ledger's earlier arithmetic gave
/// less); at eight seats 43,968 B + 192 B + 7,992 B + 96 B = 52,248 B under
/// 90,616 B (38,368 B headroom).
#[test]
fn measured_wipe_fits_one_undo_mark() {
    let (used, rows, refs, pends, ceases, shapes) = n4::measured_wipe();
    assert_eq!((rows, pends, ceases), (40, 160, 20));
    assert_eq!(shapes, [[64, 144, 0], [80, 160, 0]]);
    assert_eq!(refs, 264);
    // 40 deaths and 20 ceases are a move each; 16 records name one image,
    // 144 two; each of the 40 images is first held once (its row and +16 B
    // for the free word, against the 16 B a further reference costs).
    assert_eq!(
        used,
        60 * MOVE + 16 * 64 + 144 * 80 + 40 * (LKI_ROW + 16 - LKI_REF)
    );
    assert!(used + SPELL + undo_control(n4::S) + FULL_MARKS <= n4::capacity());
    let (used8, rows8, _, pends8, ceases8, shapes8) = n8::measured_wipe();
    assert_eq!((rows8, pends8, ceases8), (80, 320, 40));
    assert_eq!(shapes8, shapes);
    assert!(used8 + SPELL + undo_control(n8::S) + FULL_MARKS <= n8::capacity());
    assert_eq!(used8, 2 * used);
}
