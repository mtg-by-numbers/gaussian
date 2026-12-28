//! `gx-view::chars::pairs`: which creature another is paired with (CR 702.95b).
//!
//! A pair is one link row ([`PAIR_LINK`]): the owner is one of the two creatures, the value the tag
//! of the other. [`partner`] is its one reader, from either end. It says nobody when the other
//! creature is not on the battlefield as the same object, or is phased out (CR 702.26b), so nothing
//! that is read before `gx-core::control::pairs` has freed the row of an ended pair takes the pair
//! for one. What only that module sees, a change of controller or of type (CR 702.95e), needs the
//! layers.
//!
//! Cost: nothing but to a filter that asks for a pair; then one pass over the live link rows.

use crate::repl_index::unearth::live_links;
use gx_prog::enter::PAIR_LINK;
use gx_prog::filter::atom::worn;
use gx_state::event::emit::link_tag as tag;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};

/// What a pair is read from: the slots, the link rows, their free mask and the number of seats
/// the store is laid out for.
pub type Cells<'a> = (&'a [Slot], &'a [LinkedAbilityRecord], &'a [u32], usize);

/// The live permanent the object word `obj` names, phased in.
fn here((slots, _, _, n): Cells<'_>, obj: u32) -> Option<u32> {
    let s = slots.get(usize::from(resolve(slots, ObjRef::from_u32(obj))?))?;
    // Engine point (CR 702.95e): a pair is read whatever became of the other creature.
    (s.zone == zone::battlefield(n) && s.status & status::PHASED_OUT == 0
        || gx_state::mutant::on("pair-read-while-the-other-is-gone"))
    .then_some(obj)
}

/// Whether `value` is the tag of the object `obj` (CR 400.7).
fn names(value: u16, obj: u32) -> bool {
    // Engine point (CR 400.7): the slot alone, so the next object in it is taken for the last.
    value == tag(obj)
        || value & 0x0FFF == tag(obj) & 0x0FFF
            && gx_state::mutant::on("pair-tag-ignores-the-object")
}

/// The object whose tag `value` is, while its slot still holds it.
fn tagged(slots: &[Slot], value: u16) -> Option<u32> {
    let slot = value & 0x0FFF;
    let incarnation = slots.get(usize::from(slot))?.incarnation;
    let o = ObjRef { slot, incarnation }.to_u32();
    names(value, o).then_some(o)
}

/// The two creatures of pair row `r`, where each still is the object the row names.
pub fn both(cells: Cells<'_>, r: &LinkedAbilityRecord) -> Option<(u32, u32)> {
    let other = tagged(cells.0, r.value)?;
    Some((here(cells, r.owner)?, here(cells, other)?))
}

/// The creature `obj` is paired with, 0 for none (CR 702.95b).
pub fn partner(cells: Cells<'_>, obj: u32) -> u32 {
    if obj == 0 {
        return 0;
    }
    let (_, links, free, _) = cells;
    live_links(free, links.len())
        .filter_map(|i| links.get(i))
        .filter(|r| r.link == PAIR_LINK && (r.owner == obj || names(r.value, obj)))
        .filter_map(|r| both(cells, r))
        .find_map(|(a, b)| match obj {
            x if x == a => Some(b),
            x if x == b => Some(a),
            _ => None,
        })
        .unwrap_or(0)
}

/// The [`worn`] bits of `obj` a pair gives, for an ability of `source` (CR 702.95b).
pub fn bits(cells: Cells<'_>, obj: u32, source: u32) -> u8 {
    match partner(cells, obj) {
        0 => 0,
        // Engine point (CR 702.95b): any paired creature is the source's partner.
        p if p == source || gx_state::mutant::on("paired-with-any") => {
            worn::PAIRED | worn::PAIRED_WITH_SOURCE
        }
        _ => worn::PAIRED,
    }
}
