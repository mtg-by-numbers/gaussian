//! `ce`'s quiet refresh (06 "Incremental behaviour"): whether a rebuild
//! would write the entries and header `ce` already holds, so the refresh
//! keeps them.

use super::{
    CeEntry, NO_RECORD, SLOT_INPUTS, count_raw, entry_from_bytes, head, layer, layer_at, part,
    records, u16_at, zone_bit, zone_bit_of,
};
use crate::derive::{self, Facts, Program, Refresh};
use gx_state::event::emit::ce_scope;
use gx_state::event::facet;
use gx_state::zone::status;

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
    let ctl = u16_at(r.parts.ce_orders, head::SPECIAL) & 2 != 0;
    !derive::any_dirty(dr, SLOT_INPUTS, |si| {
        locked || functions(r.facts, r.prog, si) || ctl_base_moves(r, si, ctl)
    })
}

/// Whether dirty slot `si` changes the header's control bit (bit 1 of
/// [`head::SPECIAL`]: some entry changes control, or some slot's `ctl_base`
/// is away from its base, CR 613.1b) from `ctl`, the value the last build
/// wrote. Only a change of `ctl_base` can, which sets `CONTROLLER` (or
/// `ZONE`, the slot freed): a slot that went away from its base under a
/// clear bit, or came back under a set bit no control entry holds (then the
/// rebuild finds whether another slot still does). Entries are in layer
/// order, so the entry test reads layers 1 and 2 only.
fn ctl_base_moves(r: &Refresh<'_, '_, '_>, si: usize, ctl: bool) -> bool {
    if r.parts.dr.dirty_slot(si) & (facet::CONTROLLER | facet::ZONE) == 0 {
        return false;
    }
    if r.facts.slots.get(si).is_some_and(|s| s.ctl_base != 0) {
        return !ctl;
    }
    ctl && !(0..count_raw(r.parts.ce_orders))
        .map_while(|i| (layer_at(r.parts.ce_entries, i) <= layer::L2).then_some(i))
        .any(|i| {
            let e = entry_from_bytes(r.parts.ce_entries.get(CeEntry::SIZE * i..).unwrap_or(&[]));
            e.layer == layer::L2
                && r.prog.part(e.routine, e.part).map(|p| p.op) == Some(part::Op::Control)
        })
}

/// Whether slot `si` is the source of a static entry now: a face that is
/// not phased out or face down, with a static that functions in its zone
/// (CR 604.5, 604.6; the same tests as [`add_statics`]).
fn functions(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    if slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 {
        return false;
    }
    let here = zone_bit_of(slot.zone, f.n);
    here != 0
        && prog.statics(slot.card, slot.face).iter().any(|st| {
            let zones = if st.zones == 0 {
                zone_bit::BATTLEFIELD
            } else {
                st.zones
            };
            zones & here != 0
        })
}
