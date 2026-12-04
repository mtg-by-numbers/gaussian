//! Protection from a quality (CR 702.16a-e): the one test targeting,
//! blocking, damage prevention and attachment share.
//!
//! The colour and everything bits are tested inline; a face with
//! `PROTECTION_FILTERED` also reads the filters `Program::protection_filters`
//! serves, on a cold path, so a game with no filtered protection pays one bit
//! test. Design: [10-combat](../../../../docs/hld/10-combat.md).

use super::sig::{self, set_field};
use super::{
    PROTECTION_EVERYTHING, PROTECTION_FILTERED, candidate, colour_byte, colours, protection,
};
use crate::ce::part::{Program, copy_val};
use gx_prog::filter::{self, FilterCx};
use gx_state::store::d06_layers::ChEntry;

/// Whether `protected` has protection from the object `source` (its `chars`
/// entry, or a last-known-information image; `source_obj` is its object
/// reference): from everything (CR 702.16j), from one of its colours, or from
/// a quality a printed filter names (CR 702.16a). `cx.controller` is the
/// protected permanent's controller.
#[inline]
pub fn protected_from(
    prog: &dyn Program,
    protected: &ChEntry,
    source: &ChEntry,
    source_obj: u32,
    cx: &FilterCx,
) -> bool {
    let p = protection(protected);
    if p & (PROTECTION_EVERYTHING | colours(source) & 0x1f) != 0 {
        return true;
    }
    p & PROTECTION_FILTERED != 0 && filtered(prog, protected, source, source_obj, cx)
}

/// The filter half of [`protected_from`].
#[cold]
#[inline(never)]
fn filtered(
    prog: &dyn Program,
    protected: &ChEntry,
    source: &ChEntry,
    source_obj: u32,
    cx: &FilterCx,
) -> bool {
    let face = copy_val::face(protected.copy);
    if face & copy_val::PROFILE != 0 {
        return false;
    }
    prog.protection_filters(copy_val::card(protected.copy), face)
        .iter()
        .any(|f| filter::test(f, &candidate(prog, source, source_obj, f, None), cx))
}

/// The entry of a card with no `chars` entry (one in a hand, about to be
/// cast), read from its printed face: what [`protected_from`] tests as a
/// source (CR 702.16a, 105.1, 202.3).
pub fn face_entry(prog: &dyn Program, card: u16, face: u8) -> ChEntry {
    let f = prog.face(card, face);
    let mut s = 0u128;
    set_field(&mut s, sig::TYPES, 16, u64::from(f.types));
    set_field(&mut s, sig::SUPER, 8, u64::from(f.supertypes));
    set_field(&mut s, sig::COLOURS, 8, colour_byte(u64::from(f.colours)));
    let mut e = ChEntry::ZERO;
    e.signature = s.to_le_bytes();
    e.power = f.power;
    e.toughness = f.toughness;
    e.mana_value = f.mana_value;
    e.copy = copy_val::pack(card, face, 0);
    e
}
