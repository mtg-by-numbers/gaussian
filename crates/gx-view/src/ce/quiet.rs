//! `ce`'s quiet refresh (06 "Incremental behaviour"): whether a rebuild
//! would write the entries and header `ce` already holds, so the refresh
//! keeps them.

use super::{
    CeEntry, NO_RECORD, SLOT_INPUTS, count_raw, entry_from_bytes, head, part, records, special,
    zone_bit_of,
};
use crate::derive::{self, Facts, Program, Refresh};
use gx_state::event::emit::ce_scope;
use gx_state::event::facet;
use gx_state::zone::status;

/// Whether any seat in the game holds the monarch designation (CR 726.1, 726.5).
#[cold]
#[inline(never)]
pub(super) fn any_monarch(f: &Facts<'_>) -> bool {
    let bit = 1u8 << gx_state::event::designation::MONARCH;
    f.seats
        .iter()
        .take(f.n_seats)
        .any(|s| s.designations & bit != 0)
}

/// Current static-condition designation state `(any_monarch, blessing_mask)`,
/// evaluated only when `conds` is true (CR 726.5, 702.131d).
#[inline]
pub(super) fn cond_state(f: &Facts<'_>, conds: bool) -> (bool, u8) {
    if conds {
        (any_monarch(f), blessing_mask(f))
    } else {
        (false, 0)
    }
}

/// Bitmask of seats holding the city's blessing (CR 702.131c, 702.131d).
#[cold]
#[inline(never)]
fn blessing_mask(f: &Facts<'_>) -> u8 {
    let bit = 1u8 << gx_state::event::designation::CITYS_BLESSING;
    let mut m = 0u8;
    for (i, s) in f.seats.iter().take(f.n_seats.min(8)).enumerate() {
        if s.designations & bit != 0 {
            m |= 1u8 << i;
        }
    }
    m
}

/// Whether static `idx` of `(card, face)` is suppressed by its condition
/// (CR 726.5, 702.131b, 702.131d).
#[cold]
#[inline(never)]
pub(super) fn cond_blocked(
    prog: &dyn Program,
    (card, face, idx): (u16, u8, u8),
    (monarch, blessing, ctl): (bool, u8, u8),
) -> bool {
    let blessed = ctl < 8 && blessing & (1u8 << ctl) != 0;
    !part::static_cond::active(prog.static_cond(card, face, idx), monarch, blessed)
}

/// Whether any static-condition designation bit differs from the last build
/// (CR 726.5, 702.131d).
#[cold]
#[inline(never)]
fn cond_changed(f: &Facts<'_>, sp: u16) -> bool {
    (sp & head::special::MONARCH != 0) != any_monarch(f)
        || ((sp >> head::special::BLESSING_SHIFT) as u8) != blessing_mask(f)
}

/// Whether a rebuild would write the entries and header `ce` holds (06
/// "Incremental behaviour", quiet refresh): built before; no record or
/// locked set written since (the record-write count equals
/// [`derive::CE_SEEN`]); no static entry's source has a dirty input; no
/// dirty slot holds a functioning face with statics now, nor moves the
/// header's control bit ([`ctl_base_moves`]); and, while a
/// locked set is in use, no slot is dirty at all (a zone move takes the
/// moved slot out of every locked set, CR 400.7, which the header's
/// checksum reads). The dirty bits `ce` reads stay set while it is stale
/// ([`derive::takeable`]), so every slot changed since the build is in the
/// summary.
pub(super) fn quiet(r: &Refresh<'_, '_, '_>) -> bool {
    let dr = &r.parts.dr;
    if r.full || dr.view_generation(derive::CE_SEEN) != records(dr) {
        return false;
    }
    let mut locked = false;
    for i in 0..count_raw(r.parts.ce_orders) {
        let e = entry_from_bytes(r.parts.ce_entries.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        if e.record == NO_RECORD && dr.dirty_slot(e.src as u16 as usize) & SLOT_INPUTS != 0 {
            return false;
        }
        locked |= ce_scope::set(e.scope).is_some();
    }
    // Both bits are the last build's, read once (not per dirty slot).
    let sp = special(r.parts.ce_orders);
    if r.prog.has_static_conds() && cond_changed(r.facts, sp) {
        return false;
    }
    let ctl = sp & head::special::CONTROLS != 0;
    let entry = sp & head::special::CONTROL_ENTRY != 0;
    !derive::any_dirty(dr, SLOT_INPUTS, |si| {
        locked || functions(r.facts, r.prog, si) || ctl_base_moves(r, si, ctl, entry)
    })
}

/// Whether dirty slot `si` changes the header's control bit
/// ([`head::special::CONTROLS`]: some entry changes control, or some slot's
/// `ctl_base` is away from its base, CR 613.1b) from `ctl`, the value the
/// last build wrote; `entry` is its [`head::special::CONTROL_ENTRY`]. Only a
/// change of `ctl_base` can, which sets `CONTROLLER` (or `ZONE`, the slot
/// freed): a slot that went away from its base under a clear bit, or came
/// back under a set bit no control entry holds (then the rebuild finds
/// whether another slot still does). The base is the low nibble; the high
/// one is reserved (D8), as the fold and `chars` read it.
fn ctl_base_moves(r: &Refresh<'_, '_, '_>, si: usize, ctl: bool, entry: bool) -> bool {
    if r.parts.dr.dirty_slot(si) & (facet::CONTROLLER | facet::ZONE) == 0 {
        return false;
    }
    if r.facts.slots.get(si).is_some_and(|s| s.ctl_base & 0xF != 0) {
        return !ctl;
    }
    ctl && !entry
}

/// Whether slot `si` is the source of a static entry now: a face that is
/// not phased out or face down, with a static that functions in its zone
/// (CR 604.5, 604.6; the same tests as [`add_statics`]).
#[inline(never)]
fn functions(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    if slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 {
        return false;
    }
    let here = zone_bit_of(slot.zone, f.n);
    if here == 0 {
        return false;
    }
    let face = crate::chars::printed_face(prog, slot.card, slot.face);
    let statics = prog.statics(slot.card, face);
    if statics.is_empty() {
        return false;
    }
    let level = if prog.has_class_levels() {
        gx_state::event::emit::class_level(slot.ctl_base)
    } else {
        0
    };
    let cases = prog.has_cases();
    let solved = cases && gx_state::event::emit::is_solved(slot.ctl_base);
    let conds = prog.has_static_conds();
    let (monarch, blessing) = cond_state(f, conds);
    statics.iter().enumerate().any(|(idx, st)| {
        if level != 0 && level < prog.static_min_level(slot.card, face, idx as u8) {
            return false;
        }
        if cases && !solved && prog.static_requires_solved(slot.card, face, idx as u8) {
            return false;
        }
        if conds
            && cond_blocked(
                prog,
                (slot.card, face, idx as u8),
                (monarch, blessing, slot.controller()),
            )
        {
            return false;
        }
        crate::emblem::static_zones(st.zones, slot, prog, f.n) & here != 0
    })
}
