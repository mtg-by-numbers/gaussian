//! Layer 0's copy value and sublayers 1a and 1b (11 "Sublayers 1a and 1b",
//! 06 "Layers and sublayers"). The result is `CHARS_COPY`, the copiable
//! values (CR 613.2c).
//!
//! Cost: layer 0 reads the slot's status word it already loaded (one bit
//! test for 1b) and writes four bytes; a game with no copy effect runs no
//! 1a entry (they sort first, so the walk reads one entry and stops).

use super::{ChEntry, colour_byte, field, set_field, sig, sig_of};
use crate::ce::part::{Face, Program, copy_val};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Layer 0 and 1b of `slot`: the face values and the copy value. A token or
/// copy names its `base` patch (CR 111.4, 707.10); a face-down permanent
/// shows its profile (708.2), and copying it copies the profile (707.2).
pub(super) fn layer0(prog: &dyn Program, slot: &Slot) -> (Face, u32) {
    if slot.status & status::FACE_DOWN != 0 {
        let v = copy_val::pack(slot.card, copy_val::PROFILE | slot.down, 0);
        return (prog.face_down(slot.down), v);
    }
    let patch = if slot.status & (status::TOKEN | status::COPY) != 0 {
        copy_val::patch(slot.base)
    } else {
        0
    };
    let v = copy_val::pack(slot.card, slot.face, patch);
    (face_of(prog, v), v)
}

/// The face a copy value names: a face row, or a face-down profile.
pub(super) fn face_of(prog: &dyn Program, v: u32) -> Face {
    let face = copy_val::face(v);
    if face & copy_val::PROFILE != 0 {
        prog.face_down(face & !copy_val::PROFILE)
    } else {
        prog.face(copy_val::card(v), face)
    }
}

/// Sublayer 1a: `x`'s copiable values become `v` (CR 707.2, 613.2a); its
/// zone, status, controller and owner stay. A face-down member keeps its
/// profile, which 1b applies after 1a (708.10): it is the copy once turned
/// face up.
pub(super) fn apply(prog: &dyn Program, x: &mut ChEntry, v: u32) {
    let mut s = sig_of(x);
    if field(s, sig::STATUS, 16) as u16 & status::FACE_DOWN != 0 {
        return;
    }
    let f = face_of(prog, v);
    set_field(&mut s, sig::TYPES, 16, f.types as u64);
    set_field(&mut s, sig::SUPER, 8, f.supertypes as u64);
    set_field(&mut s, sig::COLOURS, 8, colour_byte(f.colours as u64));
    set_field(&mut s, sig::KEYWORDS, 48, f.keywords);
    x.signature = s.to_le_bytes();
    // The protection quality is a copiable value with its keyword (CR
    // 707.2, 702.16a; AUDIT-w5 W5-12): the copied face's, as layer 0 seeds it.
    x.protection = if f.keywords & super::kw::PROTECTION != 0 {
        f.protection
    } else {
        0
    };
    x.name = f.name;
    x.power = f.power;
    x.toughness = f.toughness;
    x.mana_value = f.mana_value;
    x.copy = v;
}
