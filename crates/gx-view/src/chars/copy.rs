//! Layer 0's copy value and sublayers 1a and 1b (11 "Sublayers 1a and 1b",
//! 06 "Layers and sublayers"). The result is `CHARS_COPY`, the copiable
//! values (CR 613.2c).
//!
//! Cost: layer 0 reads the slot's status word it already loaded (one bit
//! test for 1b) and writes four bytes (a transformed or flipped permanent
//! reads its front face's mana value too); a game with no copy effect runs no
//! 1a entry (they sort first, so the walk reads one entry and stops).
//!
//! [`ability_face`] names the face whose activated and triggered abilities
//! an object has. Cost: in a game with no copy
//! effect (`ce`'s header bit, kept by its build: [`copies`]) it reads only
//! the slot record the caller already holds; with one, one 4-byte `chars`
//! read per asked slot.

use super::{ChEntry, colour_byte, field, set_field, sig, sig_of};
use crate::ce::part::{Face, Program, copy_val, layout};
use gx_prog::copy_except::flag as ex_flag;
use gx_prog::filter::{ObjectSubtypes, object_subtypes};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::status;

/// Layer 0 and 1b of `slot`: the face values and the copy value. A token or
/// copy names its `base` patch (CR 111.4, 707.10); a face-down permanent
/// shows its profile (708.2), and copying it copies the profile (707.2).
pub(super) fn layer0(
    patches: &[Patch],
    prog: &dyn Program,
    slot: &Slot,
) -> (Face, u32, Option<ObjectSubtypes>) {
    if slot.status & status::FACE_DOWN != 0 {
        let v = copy_val::pack(slot.card, copy_val::PROFILE | slot.down, 0);
        return (prog.face_down(slot.down), v, None);
    }
    let patch = if slot.status & (status::TOKEN | status::COPY) != 0 {
        copy_val::patch(slot.base)
    } else {
        0
    };
    let v = copy_val::pack(slot.card, slot.face, patch);
    let mut f = face_of(prog, v);
    // CR 712.6d, 710.1c: a transformed or flipped permanent's mana value
    // comes from its front face's mana cost (a copy has its own values).
    if slot.face != 0 && matches!(prog.layout(slot.card), layout::TRANSFORMING | layout::FLIP) {
        f.mana_value = prog.face(slot.card, 0).mana_value;
    }
    if patch == 0 {
        return (f, v, None);
    }
    let (f, subs) = apply_patches(patches, prog, v, f);
    (f, v, subs)
}

/// The face a copy value names, with its patch chain overlaid (CR 707.9b, 707.3).
pub fn face_patched(p: &[Patch], prog: &dyn Program, v: u32) -> (Face, Option<ObjectSubtypes>) {
    let f = face_of(prog, v);
    if copy_val::patch(v) == 0 {
        (f, None)
    } else {
        apply_patches(p, prog, v, f)
    }
}

/// Overlays `v`'s patch chain oldest-to-newest onto `f` (CR 707.9b, 707.3).
#[cold]
#[inline(never)]
fn apply_patches(
    p: &[Patch],
    prog: &dyn Program,
    v: u32,
    mut f: Face,
) -> (Face, Option<ObjectSubtypes>) {
    let (mut chain, mut n, mut cur, mut steps) = ([0u16; 80], 0, copy_val::patch(v), 0);
    while cur != 0 && steps < p.len().min(80) {
        let Some(row) = p.get(usize::from(cur - 1)) else {
            break;
        };
        if row.template != 0
            && let Some(dst) = chain.get_mut(n)
        {
            *dst = row.template;
            n += 1;
        }
        (cur, steps) = (row.parent, steps + 1);
    }
    let mut subs: Option<ObjectSubtypes> = None;
    for &tid in chain.get(..n).unwrap_or(&[]).iter().rev() {
        let ex = prog.copy_except(tid);
        if ex.flags & ex_flag::SET_COLOURS != 0 {
            f.colours = ex.colours;
        }
        if ex.flags & ex_flag::SET_PT != 0 {
            (f.power, f.toughness) = (ex.power, ex.toughness);
        }
        if ex.flags & ex_flag::NO_MANA_COST != 0 {
            (f.no_cost, f.mana_value) = (true, 0);
        }
        for id in ex.add_subtypes.into_iter().filter(|&i| i != 0) {
            let k = prog.subtype_types(id);
            if k != 0 && k & f.types == 0 {
                continue;
            }
            let cur = subs.get_or_insert_with(|| {
                let face = copy_val::face(v);
                if face & copy_val::PROFILE != 0 {
                    [0; 8]
                } else {
                    object_subtypes(prog.subtypes(copy_val::card(v), face))
                }
            });
            if !cur.contains(&id)
                && let Some(c) = cur.iter_mut().find(|c| **c == 0)
            {
                *c = id;
            }
        }
    }
    (f, subs)
}

/// The face a copy value names: a face row, or a face-down profile.
pub fn face_of(prog: &dyn Program, v: u32) -> Face {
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
pub(super) fn apply(patches: &[Patch], prog: &dyn Program, x: &mut ChEntry, v: u32) {
    let mut s = sig_of(x);
    if field(s, sig::STATUS, 16) as u16 & status::FACE_DOWN != 0
        && !gx_state::mutant::on("face-down-copy-shows-copied-values")
    {
        return;
    }
    let (f, subs) = face_patched(patches, prog, v);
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
    // CR 702.73a, 707.2: changeling CDA follows the copied face's keywords.
    if f.keywords & super::kw::CHANGELING != 0 {
        x.flags |= super::ch_flag::ALL_CREATURE_TYPES;
    } else {
        x.flags &= !super::ch_flag::ALL_CREATURE_TYPES;
    }
    if let Some(subs) = subs {
        x.subtypes = subs;
        x.flags |= super::ch_flag::SUBTYPES;
    } else {
        x.subtypes = [0; 8];
        x.flags &= !super::ch_flag::SUBTYPES;
    }
    x.name = f.name;
    x.power = f.power;
    x.toughness = f.toughness;
    x.mana_value = f.mana_value;
    x.copy = v;
}

/// Whether some `ce` entry is a layer-1a copy effect (CR 613.2a): the
/// header bit `ce`'s build writes, so a game with none reads one u16.
pub fn copies(ce_orders: &[u8]) -> bool {
    crate::ce::special(ce_orders) & crate::ce::head::special::COPY != 0
}

/// The card and face whose activated and triggered abilities the object in
/// slot `si` has: none face down (CR 708.2a); the copiable values `chars`
/// computed, when a copy effect exists (`copies`, CR 707.2, 613.2a; a
/// face-down copy keeps its profile, 708.10); else the slot's own card and
/// up face, a transformed or flipped one's included (712.6d, 710.1a).
/// `chars` is `derived`'s current `chars` region.
pub fn ability_face(
    prog: &dyn Program,
    copies: bool,
    slot: &Slot,
    chars: &[u8],
    si: usize,
) -> Option<(u16, u8)> {
    if !copies {
        return (slot.status & status::FACE_DOWN == 0 && slot.face & copy_val::PROFILE == 0)
            .then(|| (slot.card, printed_face(prog, slot.card, slot.face)));
    }
    let at = ChEntry::SIZE * si + core::mem::offset_of!(ChEntry, copy);
    let v = chars
        .get(at..at + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(0, u32::from_le_bytes);
    let face = copy_val::face(v);
    (face & copy_val::PROFILE == 0).then(|| {
        let card = copy_val::card(v);
        (card, printed_face(prog, card, face))
    })
}

/// The face whose abilities an object showing face `face` of `card` has: a
/// prototyped permanent shows the prototype (face 1), but only its power,
/// toughness, mana cost and colour are the prototype's; its abilities are
/// the printed face's (CR 719.5, 719.3b). A bestowed Aura (face 1 of a card
/// with bestow) has the card's abilities too (CR 702.103b changes only its
/// types and gives it enchant creature). Every other face is its own. Cost:
/// a test of `face` for the printed face, a layout read otherwise.
pub fn printed_face(prog: &dyn Program, card: u16, face: u8) -> u8 {
    if face == 1 && matches!(prog.layout(card), layout::PROTOTYPE | layout::BESTOW) {
        0
    } else {
        face
    }
}
