//! Layer 0 of a slot: the face's values and the store's identity, zone and
//! status as `chars` seeds its entry.

use super::{ChEntry, ch_flag, chosen, colour_byte, copy, kw, seat_bit, set_field, sig};
use crate::ce::{
    self,
    part::{Program, zone_bit},
};
use crate::derive::Facts;
use crate::emblem;
use gx_state::zone;

/// The supertypes slot `si` has before any effect: its face's (or its copy
/// value's, or its face-down profile's) at layer 0 (CR 613.1a, 205.4).
pub(crate) fn printed_supertypes(f: &Facts<'_>, prog: &dyn Program, si: usize) -> u8 {
    f.slots
        .get(si)
        .map_or(0, |s| copy::layer0(f.patches, prog, s).0.supertypes)
}

/// Layer 0 of slot `si`: the face's values and the store's controller,
/// owner, zone and status (06 "Layers and sublayers"). The controller is
/// the slot's base (`ctl_base`, CR 110.2) while the store controller follows
/// a control effect away from it: one byte test per walked slot, 0 in a game
/// with no control change. `sizes` is [`sizes_live`] of `f` and `prog`,
/// asked once per walk rather than once per slot.
pub(super) fn base(f: &Facts<'_>, prog: &dyn Program, si: usize, sizes: bool) -> ChEntry {
    let mut e = ChEntry::ZERO;
    let Some(slot) = f.slots.get(si) else {
        return e;
    };
    if slot.zone == zone::NONE {
        return e;
    }
    let (face, copy, subs) = copy::layer0(f.patches, prog, slot);
    let zb = ce::zone_bit_of(slot.zone, f.n);
    let mut s = 0u128;
    set_field(&mut s, sig::TYPES, 16, face.types as u64);
    set_field(&mut s, sig::SUPER, 8, face.supertypes as u64);
    set_field(&mut s, sig::COLOURS, 8, colour_byte(face.colours as u64));
    let ctl = match slot.ctl_base & 0xF {
        0 => slot.controller(),
        b => b - 1,
    };
    set_field(&mut s, sig::CTL, 8, seat_bit(ctl as usize) as u64);
    set_field(
        &mut s,
        sig::OWNER,
        8,
        seat_bit(slot.owner() as usize) as u64,
    );
    set_field(&mut s, sig::ZONE, 8, zb as u64);
    set_field(
        &mut s,
        sig::STATUS,
        16,
        emblem::status_bits(slot, zb, face.types),
    );
    set_field(&mut s, sig::KEYWORDS, 48, face.keywords);
    e.signature = s.to_le_bytes();
    if face.keywords & (kw::PROTECTION | kw::CHANGELING) != 0 {
        if face.keywords & kw::PROTECTION != 0 {
            e.protection = face.protection;
        }
        // CR 702.73a: changeling CDA grants every creature type in all zones
        // (layer 4, surviving layer-6 ability removal; cleared by SetSubtypes).
        if face.keywords & kw::CHANGELING != 0
            && !(gx_state::mutant::on("changeling-battlefield-only")
                && zb != ce::part::zone_bit::BATTLEFIELD)
        {
            e.flags |= ch_flag::ALL_CREATURE_TYPES;
        }
    }
    e.name = if emblem::has_none(zb, face.types, slot.cmdr) {
        0
    } else {
        face.name
    };
    e.power = face.power;
    e.toughness = face.toughness;
    // CR 208.2b, 614.12a: the size its controller chose as it entered is its
    // base power and toughness (layer 7b), so an effect that reads the size
    // after it enters reads the chosen one. The mark is read only for an
    // entry that lists sizes.
    if let Some(size) = sizes.then(|| chosen_size(f, prog, si)).flatten() {
        (e.power, e.toughness) = size;
    }
    e.mana_value = stack_mana_value(face.mana_value, slot, zb);
    e.copy = copy;
    if let Some(subs) = subs {
        e.subtypes = subs;
        e.flags |= ch_flag::SUBTYPES;
    }
    e.set_controller(ctl);
    e
}

/// Whether any object can carry a chosen size now (CR 208.2b, 614.12a): a
/// live link row and a program with entries. Without both, [`chosen_size`]
/// is `None` for every slot; neither changes during one walk.
pub(super) fn sizes_live(f: &Facts<'_>, prog: &dyn Program) -> bool {
    chosen::any_live(f) && prog.has_entries()
}

/// The size the object in `si` chose as it entered (CR 208.2b, 614.12a), if
/// its entry lists sizes and its controller answered: the listed size at the
/// index the entry mark holds. Past the bitmap test for a live link row, the
/// program's entry is asked before any row is read, so an
/// object whose entry lists no sizes (every compiled card today) reads no
/// link row.
fn chosen_size(f: &Facts<'_>, prog: &dyn Program, si: usize) -> Option<(i16, i16)> {
    let slot = f.slots.get(si)?;
    let obj = gx_state::store::ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    if !sizes_live(f, prog) {
        return None;
    }
    let face = super::printed_face(prog, slot.card, slot.face);
    let entry = prog.entry(slot.card, face);
    if !entry.chooses_size() {
        return None;
    }
    let i = chosen::size_index(f, obj)?;
    entry.sizes.get(usize::from(i)).copied().flatten()
}

/// A spell's mana value: the face's, plus the X chosen for it while it is on
/// the stack (CR 202.3e). An ability on the stack reuses `cast_x` for
/// its subject's LKI row, so it adds nothing; off the stack X counts as 0
/// (CR 107.3g).
pub(super) fn stack_mana_value(
    face_value: u8,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    zone_b: u8,
) -> u8 {
    if zone_b == zone_bit::STACK && slot.stack_source == 0 {
        face_value.saturating_add(u8::try_from(slot.cast_x).unwrap_or(u8::MAX))
    } else {
        face_value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ce::part::NoProgram;
    use crate::derive::Source;
    use core::sync::atomic::Ordering;
    use gx_state::store::n4::Store;

    /// One live link row of another kind and every slot's card without a size
    /// entry: seeding reads no link row (#2150).
    #[test]
    fn a_slot_without_a_size_entry_reads_no_link_row() {
        let mut g = Store::EMPTY;
        g.links_free[0] &= !1;
        g.links[0].link = chosen::CHOSEN_TYPE_LINK;
        let f = g.facts();
        chosen::LINK_READS.store(0, Ordering::Relaxed);
        for si in 0..64 {
            assert_eq!(chosen_size(&f, &NoProgram, si), None);
        }
        assert_eq!(chosen::LINK_READS.load(Ordering::Relaxed), 0);
    }
}
