//! Layer 0 of a slot: the face's values and the store's identity, zone and
//! status as `chars` seeds its entry.

use super::trace::Would;
use super::{ChEntry, ch_flag, chosen, colour_byte, copy, kw, seat_bit, set_field, sig};
use crate::ce::{
    self,
    part::{Program, copy_val, zone_bit},
};
use crate::derive::Facts;
use crate::emblem;
use gx_state::zone;

/// The supertypes slot `si` has before any effect: its face's (or its copy
/// value's, or its face-down profile's) at layer 0 (CR 613.1a, 205.4).
pub(crate) fn printed_supertypes(f: &Facts<'_>, prog: &dyn Program, si: usize) -> u8 {
    f.slots.get(si).map_or(0, |s| {
        let (mut face, v) = copy::layer0_of(f, prog, s);
        if copy_val::patch(v) != 0 {
            copy::apply_patch_face(prog, f.patches, v, &mut face, None);
        }
        face.supertypes
    })
}

/// Engine point `fused-colours-first-half` (CR 709.4d), cold: a fused split
/// spell on the stack has the colours of its first half alone, not of both
/// halves combined. Debug builds only.
#[inline(always)]
fn fused_colours_first_half(
    prog: &dyn Program,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    copy: u32,
    face: &mut crate::ce::part::Face,
    n: usize,
) {
    if gx_state::mutant::on("fused-colours-first-half") && slot.zone == zone::stack(n) {
        let card = copy_val::card(copy);
        if copy_val::face(copy) == 0 && prog.split_flags(card) & crate::ce::part::split::FUSE != 0 {
            face.colours = prog.face(card, 1).colours;
        }
    }
}

/// Layer 0 of slot `si`: the face's values and the store's controller,
/// owner, zone and status (06 "Layers and sublayers"). The controller is
/// the slot's base (`ctl_base`, CR 110.2) while the store controller follows
/// a control effect away from it: one byte test per walked slot, 0 in a game
/// with no control change. `sizes` is [`sizes_live`] of `f` and `prog`,
/// asked once per walk rather than once per slot.
/// Writes layer 0 of slot `si` directly into `e`, avoiding a 56-byte return copy.
#[inline]
pub(super) fn write_base(
    f: &Facts<'_>,
    prog: &dyn Program,
    si: usize,
    sizes: bool,
    e: &mut ChEntry,
) {
    *e = ChEntry::ZERO;
    let Some(slot) = f.slots.get(si) else {
        return;
    };
    write_base_slot(f, prog, si, slot, sizes, e);
}

/// [`write_base`] of `si` as it would stand [`Would`]: face up, as a spell, or turned face down.
#[cold]
#[inline(never)]
pub(super) fn write_base_would(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, would): (usize, Would),
    sizes: bool,
    e: &mut ChEntry,
) {
    *e = ChEntry::ZERO;
    let Some(&raw) = f.slots.get(si) else {
        return;
    };
    let mut slot = raw;
    match would {
        Would::FaceUp | Would::FaceDown(_) => slot.status &= !zone::status::FACE_DOWN,
        Would::Spell { by, face, down } => as_spell(&mut slot, f.n, (by, face, down)),
    }
    write_base_slot(f, prog, si, &slot, sizes, e);
    if let Would::FaceDown(profile) = would {
        turn_down(prog, profile, e);
    }
}

/// Gives the entry `e` of a card where it is the characteristics of the face-down profile `profile`, and
/// none of its own (CR 702.37c, 708.2a). Its zone, owner and controller stay.
fn turn_down(prog: &dyn Program, profile: u8, e: &mut ChEntry) {
    let face = prog.face_down(profile);
    let mut s = u128::from_le_bytes(e.signature);
    set_field(&mut s, sig::TYPES, 16, face.types.into());
    set_field(&mut s, sig::SUPER, 8, face.supertypes.into());
    set_field(&mut s, sig::COLOURS, 8, colour_byte(face.colours.into()));
    set_field(&mut s, sig::KEYWORDS, 48, face.keywords);
    e.signature = s.to_le_bytes();
    (e.name, e.mana_value) = (face.name, face.mana_value);
    (e.power, e.toughness) = (face.power, face.toughness);
    e.protection = face.protection;
    e.flags &= !ch_flag::ALL_CREATURE_TYPES;
    e.copy = copy_val::pack(0, copy_val::PROFILE | profile, 0);
}

/// Makes `slot` the spell its card would be with its face `face` up, or the face-down profile
/// `down`, cast by seat `by` with X at 0 (CR 601.2a, 601.3e, 708.4).
fn as_spell(
    slot: &mut gx_state::store::d01_store_identity_zones::Slot,
    n: usize,
    (by, face, down): (u8, u8, Option<u8>),
) {
    slot.zone = zone::stack(n);
    slot.face = face;
    slot.cast_x = 0;
    slot.cast_as = gx_state::event::emit::cast_as::NORMAL;
    slot.status &= !zone::status::FACE_DOWN;
    slot.set_controller(by);
    slot.ctl_base = 0;
    if let Some(profile) = down {
        slot.status |= zone::status::FACE_DOWN;
        slot.cast_as = gx_state::event::emit::cast_as::FACE_DOWN;
        slot.down = profile;
    }
}

/// Engine points (CR 205.2a, 205.4a, 205.4d, 205.4g): wrong, layer 0 keeps
/// only the face's first card type, or drops its legendary or snow supertype.
#[inline(always)]
fn face_points(face: &mut crate::ce::part::Face) {
    if gx_state::mutant::on("face-first-type-only") {
        face.types &= face.types.wrapping_neg();
    }
    if gx_state::mutant::on("legends-demoted") {
        face.supertypes &= !crate::sba_cand::ty::LEGENDARY;
    }
    if gx_state::mutant::on("snows-demoted") {
        // Snow is bit 3 of the supertype byte (CR 205.4g).
        face.supertypes &= !(1 << 3);
    }
}

#[inline(always)]
pub(super) fn write_base_slot(
    f: &Facts<'_>,
    prog: &dyn Program,
    si: usize,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    sizes: bool,
    e: &mut ChEntry,
) {
    if slot.zone == zone::NONE {
        return;
    }
    let (mut face, copy) = copy::layer0_of(f, prog, slot);
    if copy_val::more_than_a_face(copy) {
        copy::shown(prog, f.patches, copy, &mut face, e);
    }
    // Test-only wrong engines (CR 200.3, 205.2c): a token reads no colour, or
    // no card type.
    if slot.status & zone::status::TOKEN != 0 {
        if gx_state::mutant::on("token-colour-unread") {
            face.colours = 0;
        }
        if gx_state::mutant::on("token-types-unread") {
            face.types = 0;
        }
    }
    face_points(&mut face);
    fused_colours_first_half(prog, slot, copy, &mut face, f.n);
    let zb = ce::zone_bit_of(slot.zone, f.n);
    let mut s = 0u128;
    set_field(&mut s, sig::TYPES, 16, face.types as u64);
    set_field(&mut s, sig::SUPER, 8, face.supertypes as u64);
    set_field(&mut s, sig::COLOURS, 8, colour_byte(face.colours as u64));
    let ctl = super::seed::base_controller(slot);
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
        emblem::status_bits(slot, copy::shown_status(f, prog, slot), zb, face.types),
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
    e.mana_value = stack_mana_value(face.mana_value, slot, zb, prog, copy);
    e.copy = copy;
    e.set_controller(ctl);
}

/// Whether any object can carry a chosen size now (CR 208.2b, 614.12a): a
/// live link row and a program whose entries list sizes. Without both, [`chosen_size`]
/// is `None` for every slot; neither changes during one walk.
pub(super) fn sizes_live(f: &Facts<'_>, prog: &dyn Program) -> bool {
    chosen::any_live(f) && prog.has_entry_sizes()
}

/// The size the object in `si` chose as it entered (CR 208.2b, 614.12a), if
/// its entry lists sizes and its controller answered: the listed size at the
/// index the entry mark holds. Past [`sizes_live`], the program's entry is asked
/// before any row is read, so an object whose entry lists no sizes reads no link
/// row.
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

/// A spell's mana value: the face's, plus the X chosen for it once per `{X}`
/// in the cost of `copy`'s face while it is on the stack (CR 202.3e). An
/// ability on the stack reuses `cast_x` for its subject's LKI row, so it adds
/// nothing; off the stack X counts as 0 (CR 107.3g).
pub(super) fn stack_mana_value(
    face_value: u8,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    zone_b: u8,
    prog: &dyn Program,
    copy: u32,
) -> u8 {
    if let Some(v) = bent_value(face_value, slot, zone_b, prog) {
        return v;
    }
    if zone_b == zone_bit::STACK && slot.stack_source == 0 && slot.cast_x != 0 {
        let x = u8::try_from(slot.cast_x).unwrap_or(u8::MAX);
        face_value.saturating_add(x.saturating_mul(x_times(prog, copy)))
    } else {
        face_value
    }
}

/// The mana value of the spell with entry `e` cast for `x`, whole: the entry holds no more than 255 (CR 202.3e, 107.3).
/// `x` is `None` of an object that is no spell on the stack. Known limit: a spell that left the stack is known by its
/// entry alone, so its value stays at 255 for a trigger that still waits (CR 608.2h).
pub fn whole_mana_value(
    prog: &dyn Program,
    patches: &[gx_state::store::d11_copy_faces::Patch],
    e: &ChEntry,
    x: Option<u32>,
) -> u32 {
    let held = u32::from(e.mana_value);
    // Engine point (CR 202.3e): wrong, a mana value is 255 at most.
    if held != u32::from(u8::MAX) || gx_state::mutant::on("mana-value-stops-at-255") {
        return held;
    }
    let of_x = x.map_or(0, |x| x.saturating_mul(x_times(prog, e.copy).into()));
    let face = u32::from(super::own_mana_value(prog, patches, e.copy));
    held.max(face.saturating_add(of_x))
}

/// A slot's `cast_as` byte for a spell cast for its alternative cost from
/// the graveyard (`gx_core::control::cast::origin::FLASHBACK`, CR 118.9).
const FLASHBACK: u8 = 8;

/// The wrong engines' mana value of a cast spell on the stack: the mana of
/// the alternative cost it was cast for (point `alt-cost-is-mana-value`,
/// CR 118.9c), or its face's plus its additional cost (point
/// `additional-in-mana-value`, CR 118.8d). `None` for the right engine and
/// where neither applies.
#[inline(always)]
fn bent_value(
    face_value: u8,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    zone_b: u8,
    prog: &dyn Program,
) -> Option<u8> {
    let alt = gx_state::mutant::on("alt-cost-is-mana-value");
    let addl = gx_state::mutant::on("additional-in-mana-value");
    if !(alt || addl) || zone_b != zone_bit::STACK || slot.stack_source != 0 {
        return None;
    }
    let sum = |p: gx_prog::spell::Pips| p.iter().fold(0u8, |a, &n| a.saturating_add(n));
    let spell = prog.spell(slot.card, slot.face)?;
    if alt && slot.cast_as == FLASHBACK {
        let c = super::casting_active(prog, slot.card, slot.face).find(|c| c.flashback())?;
        return Some(sum(c.cost(spell.cost)));
    }
    addl.then(|| face_value.saturating_add(sum(spell.additional)))
}

/// How many `{X}` the cost of copiable values `copy` has (CR 107.3a, 118.9c,
/// 202.3e): read only for a spell with an X on the stack. At least 1 so an X
/// set for a face whose row counts none still counts once, except when the X
/// belongs only to an alternative madness cost (`s.x == 0`, `madness_x != 0`):
/// an alternative cost does not change a spell's mana value (CR 118.9c).
fn x_times(prog: &dyn Program, copy: u32) -> u8 {
    let face = copy_val::face(copy);
    if face & copy_val::PROFILE != 0 {
        return 1;
    }
    let card = copy_val::card(copy);
    prog.spell(card, face).map_or(1, |s| {
        if s.x == 0 && prog.madness_x(card, face) != 0 {
            0
        } else {
            s.x.max(1)
        }
    })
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
        g.links[0].link = gx_prog::chosen::link(gx_prog::chosen::kind::TYPE);
        let f = g.facts();
        chosen::LINK_READS.store(0, Ordering::Relaxed);
        for si in 0..64 {
            assert_eq!(chosen_size(&f, &NoProgram, si), None);
        }
        assert_eq!(chosen::LINK_READS.load(Ordering::Relaxed), 0);
    }

    /// CR 118.9c, 202.3e: an `{X}` in a madness alternative cost does not add
    /// X to the spell's mana value on the stack when its printed cost has none.
    #[test]
    fn madness_x_does_not_add_to_stack_mana_value() {
        struct P;
        impl Program for P {
            fn face(&self, _: u16, _: u8) -> crate::ce::part::Face {
                crate::ce::part::Face {
                    mana_value: 5,
                    ..NoProgram.face(0, 0)
                }
            }
            fn spell(&self, _: u16, _: u8) -> Option<gx_prog::spell::Spell<'_>> {
                Some(gx_prog::spell::Spell::EMPTY)
            }
            fn madness_x(&self, _: u16, _: u8) -> u8 {
                1
            }
        }
        let mut s = Store::EMPTY.slots[0];
        s.cast_x = 4;
        let copy = copy_val::pack(1, 0, 0);
        assert_eq!(stack_mana_value(5, &s, zone_bit::STACK, &P, copy), 5);
    }
}
