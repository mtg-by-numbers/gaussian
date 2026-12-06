//! `gx-view::ce::part::printed`: a face's printed entry counters, moved out
//! of [`super`] unchanged (the file-length cap).

use super::Program;

/// The amount of counter kind `kind` face `face` of card `card` enters with
/// (CR 122.6): a planeswalker's printed loyalty (CR 306.5b) or a battle's
/// printed defense (CR 310.4b), as its [`Program::entry`] rows hold it. 0 for
/// a face that enters with none.
pub fn printed_counter<P: Program + ?Sized>(p: &P, card: u16, face: u8, kind: u8) -> i16 {
    let e = p.entry(card, face);
    for (id, n) in e.counters {
        if id != 0 && id == kind {
            return i16::from(n);
        }
    }
    0
}
