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
    // CR 208.2b, 614.12a: the size its controller chose as it entered is its
    // base power and toughness (layer 7b), so an effect that reads the size
    // after it enters reads the chosen one. One mark read per slot, and none
    // in a game with no live link row.
    if let Some(size) = chosen_size(f, prog, si) {
        (e.power, e.toughness) = size;
    }
    e.mana_value = stack_mana_value(face.mana_value, slot, zb);
    e.copy = copy;
    e.set_controller(ctl);
    e
}

/// The loyalty of slot `slot` (CR 306.5): its loyalty counters while it is on
/// the battlefield (CR 306.5c), and the number printed on its card in every
/// other zone (CR 306.5a, [`Program::printed_loyalty`]). Counters stay with a
/// phased-out permanent, which is still on the battlefield (CR 702.26b).
pub fn loyalty(f: &Facts<'_>, prog: &dyn Program, slot: usize) -> Option<i16> {
    let s = f.slots.get(slot)?;
    Some(if s.zone == zone::battlefield(f.n) {
        crate::sba_cand::counters_of(f, s, crate::sba_cand::counter::LOYALTY) as i16
    } else {
        prog.printed_loyalty(s.card, s.face)
    })
}

/// The defense of slot `slot` (CR 310.4): its defense counters while it is on
/// the battlefield (CR 310.4c), and the number printed on its card in every
/// other zone (CR 310.4a, [`Program::printed_defense`]).
pub fn defense(f: &Facts<'_>, prog: &dyn Program, slot: usize) -> Option<i16> {
    let s = f.slots.get(slot)?;
    Some(if s.zone == zone::battlefield(f.n) {
        crate::sba_cand::counters_of(f, s, crate::sba_cand::counter::DEFENSE) as i16
    } else {
        prog.printed_defense(s.card, s.face)
    })
}

/// The size the object in `si` chose as it entered (CR 208.2b, 614.12a), if
/// its face lists sizes and its controller answered: the listed size at the
/// index the entry mark holds. `None` for every other object, which pays only
/// the link-pool bitmap test.
fn chosen_size(f: &Facts<'_>, prog: &dyn Program, si: usize) -> Option<(i16, i16)> {
    let slot = f.slots.get(si)?;
    let obj = gx_state::store::ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let i = chosen::size_index(f, obj)?;
    let face = super::printed_face(prog, slot.card, slot.face);
    prog.entry(slot.card, face)
        .sizes
        .get(usize::from(i))
        .copied()
        .flatten()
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
