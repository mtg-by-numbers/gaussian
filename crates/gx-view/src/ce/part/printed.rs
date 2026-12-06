//! `gx-view::ce::part::printed`: the printed amounts a face enters with, read
//! through [`Program::entry`], and the default creature-type test of a
//! subtype id ([`Program::is_creature_subtype`], moved here for the
//! file-length cap).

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

/// [`Program::is_creature_subtype`]'s default body (CR 205.3m, 702.73a): the
/// id's [`Program::subtype_types`] when non-zero, else any id that is not a
/// basic land subtype.
pub(super) fn creature_subtype<P: Program + ?Sized>(p: &P, id: u16) -> bool {
    let kind = p.subtype_types(id);
    if kind != 0 {
        kind & (gx_prog::subtype_kinds::ty::CREATURE | gx_prog::subtype_kinds::ty::KINDRED) != 0
    } else {
        id != 0 && !p.basic_land_subtypes().contains(&id)
    }
}
