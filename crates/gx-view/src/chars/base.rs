//! Layer 0 of a slot: the face's values and the store's identity, zone and
//! status as `chars` seeds its entry.

use super::{ChEntry, ch_flag, colour_byte, copy, kw, seat_bit, set_field, sig};
use crate::ce::{
    self,
    part::{Program, zone_bit},
};
use crate::derive::Facts;
use crate::emblem;
use gx_state::zone;

/// Layer 0 of slot `si`: the face's values and the store's controller,
/// owner, zone and status (06 "Layers and sublayers"). The controller is
/// the slot's base (`ctl_base`, CR 110.2) while the store controller follows
/// a control effect away from it: one byte test per walked slot, 0 in a game
/// with no control change.
pub(super) fn base(f: &Facts<'_>, prog: &dyn Program, si: usize) -> ChEntry {
    let mut e = ChEntry::ZERO;
    let Some(slot) = f.slots.get(si) else {
        return e;
    };
    if slot.zone == zone::NONE {
        return e;
    }
    let (face, copy) = copy::layer0(prog, slot);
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
        if face.keywords & kw::CHANGELING != 0 {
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
    e.mana_value = stack_mana_value(face.mana_value, slot, zb);
    e.copy = copy;
    e.set_controller(ctl);
    e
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
