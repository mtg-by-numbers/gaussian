//! `gx-view::chars` keyword bits: the masks, the read, and layer 6's
//! keyword counters.
//!
//! Design: [02 "Keyword bits"](../../../../docs/hld/02-ir-program-filters.md)
//! and [06-layers.md](../../../../docs/hld/06-layers.md).

use super::{Walk, field, set_field, sig, sig_of};
use crate::derive::{self, Facts};
use gx_state::store::d06_layers::ChEntry;

/// The 48 keyword masks of the signature's `keywords` field (02 "Keyword
/// bits", generated from 02-signature.toml): `chars::has(e, kw::FLYING)`.
/// A keyword without a bit is read from the object's ability list.
pub use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

/// Whether entry `e` has every keyword in `mask` after layer 6.
#[inline]
pub fn has(e: &ChEntry, mask: u64) -> bool {
    super::keywords(e) & mask == mask
}

/// Entry `e` with its 48 keyword bits replaced by `bits` (CR 613.1f, 613.7):
/// the set a filter read at some point inside the layer-6 walk sees, rather
/// than the entry the walk ends with.
pub fn with_keywords(e: &ChEntry, bits: u64) -> ChEntry {
    let mut s = sig_of(e);
    set_field(&mut s, sig::KEYWORDS, 48, bits);
    let mut out = *e;
    out.signature = s.to_le_bytes();
    out
}

/// Where an [`crate::ce::part::Op::AddKeywords`] part that grants protection
/// holds its quality: `arg` bits 48 to 55, a colours mask (CR 702.16a).
pub const PROTECTION_ARG: u32 = 48;

/// Where an [`crate::ce::part::Op::AddKeywords`] part that grants landwalk
/// holds its landwalk byte: `arg` bits 48 to 55 (CR 702.14a, 702.14b, 613.1f).
/// Bits 0..=4 hold the basic land types (WUBRG order) and bits 5..=7 hold a
/// [`landwalk_variant`] code (0 for none).
pub const LANDWALK_ARG: u32 = 48;

/// Low 5 bits of a landwalk byte: Plains, Island, Swamp, Mountain, Forest.
pub const LANDWALK_BASIC_MASK: u8 = 0x1f;

/// Bit shift of the 3-bit non-basic landwalk variant code inside a landwalk byte.
pub const LANDWALK_VARIANT_SHIFT: u32 = 5;

/// Non-basic landwalk variant codes carried in bits 5..=7 of `Face::landwalk`
/// and of a layer-6 granted landwalk byte (CR 702.14a, 702.14b).
pub mod landwalk_variant {
    /// No non-basic landwalk variant (basic land types only).
    pub const NONE: u8 = 0;
    /// Nonbasic landwalk (land without the Basic supertype).
    pub const NONBASIC: u8 = 1;
    /// Legendary landwalk.
    pub const LEGENDARY: u8 = 2;
    /// Snow landwalk.
    pub const SNOW: u8 = 3;
    /// Desertwalk (land with the Desert subtype).
    pub const DESERT: u8 = 4;
    /// Snow forestwalk (Snow Forest land).
    pub const SNOW_FOREST: u8 = 5;
    /// Snow swampwalk (Snow Swamp land).
    pub const SNOW_SWAMP: u8 = 6;
    /// Artifact landwalk (Artifact Land).
    pub const ARTIFACT: u8 = 7;
}

/// The landwalk byte a layer-6 `AddKeywords` part with `arg` grants, if it
/// grants landwalk (CR 702.14a, 613.1f).
pub fn granted_landwalk_byte(arg: u64) -> Option<u8> {
    let byte = (arg >> LANDWALK_ARG) as u8;
    (arg & kw::LANDWALK != 0 && byte != 0).then_some(byte)
}

/// Where an [`crate::ce::part::Op::AddKeywords`] part that grants ward holds
/// its compact ward code byte: `arg` bits 56 to 63 (CR 702.21a), disjoint from
/// [`PROTECTION_ARG`] (bits 48 to 55).
pub const WARD_ARG: u32 = 56;

/// The high half of that byte when the cost is life (CR 119.4), 1 to 15 in the low half: the bit that
/// no compact mana cost sets.
pub const WARD_LIFE: u8 = 0x80;

/// Where an [`crate::ce::part::Op::AddKeywords`] part that grants toxic holds
/// its value N (1 to 255): `arg` bits 56 to 63, the same byte as
/// [`WARD_ARG`]; a part grants at most one valued keyword, so the two never
/// meet (CR 702.164a, 613.1f).
pub const TOXIC_ARG: u32 = 56;

/// Where an [`crate::ce::part::Op::AddKeywords`] part that grants protection
/// from a quality holds its filter id (1 to 255, `Program::granted_protection_filter`):
/// `arg` bits 56 to 63, the byte [`WARD_ARG`] and [`TOXIC_ARG`] share. The part
/// grants no other valued keyword, and holds [`PROTECTION_FILTERED`] in its
/// protection byte (CR 702.16a, 613.1f).
pub const PROTECTION_ID_ARG: u32 = 56;

/// The filter id a layer-6 `AddKeywords` part with `arg` grants, if it grants
/// protection from a quality (CR 702.16a).
pub fn granted_filter_id(arg: u64) -> Option<u8> {
    let filtered = (arg >> PROTECTION_ARG) as u8 & PROTECTION_FILTERED != 0;
    let id = (arg >> PROTECTION_ID_ARG) as u8;
    (arg & kw::PROTECTION != 0 && filtered && id != 0).then_some(id)
}

/// Bit 5 of `protection: u8`: protection from everything (CR 702.16j).
pub const PROTECTION_EVERYTHING: u8 = 1 << 5;

/// Bit 6 of `protection: u8`: the face also has protection from what
/// `Program::protection_filters` matches (CR 702.16a).
pub const PROTECTION_FILTERED: u8 = 1 << 6;

/// Bit 7 of `protection: u8`: one of the face's protection filters reads the
/// source's entry choice, so a protection check fills its filter context from
/// the protected permanent's own choice before it tests (CR 607.2). Equal to
/// `gx_compile::mech::PROTECTED_BY_CHOSEN`.
pub const PROTECTION_CHOSEN: u8 = 1 << 7;

/// Where an [`crate::ce::part::Op::AddKeywords`] part that grants "hexproof from [quality]" holds
/// its colour byte, as `Program::hexproof_from` has it: `arg` bits 48 to 55 (CR 702.11d), the byte
/// [`PROTECTION_ARG`] and [`LANDWALK_ARG`] share; a part grants one keyword with a quality.
pub const HEXPROOF_ARG: u32 = 48;

/// Where such a part holds the one card type it grants hexproof from, as its bit number plus one, 0
/// for none: `arg` bits 56 to 63 (CR 702.11d), the byte [`PROTECTION_ID_ARG`] shares.
pub const HEXPROOF_TYPE_ARG: u32 = 56;

/// The colour byte and the card type (its bit number plus one, 0 for none) that a layer-6
/// `AddKeywords` part with `arg` grants hexproof from, if it does (CR 702.11d, 613.1f).
pub fn granted_hexproof(arg: u64) -> Option<(u8, u8)> {
    let (byte, ty) = (
        (arg >> HEXPROOF_ARG) as u8,
        (arg >> HEXPROOF_TYPE_ARG) as u8,
    );
    (arg & kw::HEXPROOF_FROM != 0 && (byte, ty) != (0, 0)).then_some((byte, ty))
}

/// Bit 5 of `Program::hexproof_from`'s colour byte: hexproof from colourless
/// (CR 702.11d, 105.2c). Equal to `gx_compile::mech::HEXPROOF_COLOURLESS`.
pub const HEXPROOF_COLOURLESS: u8 = 1 << 5;

/// Bit 6 of `Program::hexproof_from`'s colour byte: hexproof from multicoloured
/// (CR 702.11d, 105.2b). Equal to `gx_compile::mech::HEXPROOF_MULTICOLOURED`.
pub const HEXPROOF_MULTICOLOURED: u8 = 1 << 6;

/// Bit 7 of `Program::hexproof_from`'s colour byte: hexproof from monocoloured
/// (CR 702.11d, 105.2a). Equal to `gx_compile::mech::HEXPROOF_MONOCOLOURED`.
pub const HEXPROOF_MONOCOLOURED: u8 = 1 << 7;

/// Bits 5..=7 of `Program::hexproof_from`'s colour byte: colour-count qualities.
pub const HEXPROOF_COLOUR_COUNTS: u8 =
    HEXPROOF_COLOURLESS | HEXPROOF_MULTICOLOURED | HEXPROOF_MONOCOLOURED;

/// The colours entry `e` has protection from (CR 702.16a): its protection
/// byte while it has the keyword.
pub fn protection(e: &ChEntry) -> u8 {
    if has(e, kw::PROTECTION) {
        protection_points(e.protection)
    } else {
        0
    }
}

/// Engine points (CR 702.16g, 702.16i): wrong, a protection from two colours
/// keeps only the first, or a protection from each colour keeps only the
/// last. Debug builds only.
#[inline(always)]
fn protection_points(p: u8) -> u8 {
    let colours = p & 0x1f;
    if colours != 0 && gx_state::mutant::on("protection-first-colour-only") {
        p & !0x1f | colours.isolate_lowest_one()
    } else if colours != 0 && gx_state::mutant::on("protection-last-colour-only") {
        p & !0x1f | 1 << (7 - colours.leading_zeros())
    } else {
        p
    }
}

/// Visits each live keyword counter in the spill chain starting at `spill` as
/// `(stamp, keyword_bit)`; sets `*any = true` when the chain holds any keyword
/// counter (CR 122.1b).
#[inline(always)]
pub(super) fn slot_counters(
    pool: &[gx_state::store::d01_store_identity_zones::CounterCell],
    spill: u16,
    any: &mut bool,
    mut visit: impl FnMut(u32, u64),
) {
    use gx_state::event::counter::{KEYWORD_FROM, KEYWORD_TO, is_keyword};
    // CR 122.1b: every keyword bit's counter id lies below the next range.
    const _: () = assert!(super::kw::NAMES.len() <= (KEYWORD_TO - KEYWORD_FROM) as usize);
    let mut cell = usize::from(spill);
    for _ in 0..pool.len() {
        let Some(c) = pool.get(cell) else { break };
        let id = (c.cell & 0xff) as u8;
        if c.cell >> 8 != 0 && is_keyword(id) {
            *any = true;
            visit(
                c.stamp,
                1u64.checked_shl(u32::from(id - KEYWORD_FROM)).unwrap_or(0),
            );
        }
        cell = usize::from(c.next);
    }
}

/// Layer 6's keyword counters (CR 122.1b, 613.1f) stamped in `lo..hi`:
/// counter id `KEYWORD_FROM + k` grants keyword bit `k` to every member
/// of `set` (bounded by `high().div_ceil(32)`) that has one. Keyword counters
/// always live in the spill pool. Returns whether a member has a keyword
/// counter of any timestamp.
pub(super) fn keyword_counters_pass(
    f: &Facts<'_>,
    walk: &mut [ChEntry],
    set: &[u32],
    lo: u64,
    hi: u64,
) -> bool {
    let mut any = false;
    let pool = f.counter_spill;
    #[cfg(debug_assertions)]
    super::members::bump_words_visited(set.len());
    for si in derive::members(set) {
        let (Some(s), Some(x)) = (f.slots.get(si), walk.get_mut(si)) else {
            continue;
        };
        let mut add = 0u64;
        slot_counters(pool, s.spill, &mut any, |stamp, bit| {
            if (lo..hi).contains(&u64::from(stamp)) {
                add |= bit;
            }
        });
        if add != 0 {
            let mut sg = sig_of(x);
            let kw = field(sg, sig::KEYWORDS, 48);
            set_field(&mut sg, sig::KEYWORDS, 48, kw | add);
            x.signature = sg.to_le_bytes();
        }
    }
    any
}

impl Walk<'_, '_> {
    /// [`keyword_counters_pass`] over R. A walk changes neither R nor a
    /// counter, so once a pass found no member with a keyword counter, the
    /// windows of the later layer-6 entries hold nothing either.
    pub(super) fn keyword_counters(&mut self, lo: u64, hi: u64) {
        if !self.keyword_cells {
            return;
        }
        let set = self.sets.get(..self.words).unwrap_or(&[]);
        self.keyword_cells = keyword_counters_pass(self.f, self.walk, set, lo, hi);
    }

    /// Least timestamp `>= from` of a live keyword counter on R whose keyword
    /// bit meets `mask` (CR 122.1b, 613.7c, 613.8a). Clears `self.keyword_cells`
    /// when a full scan of R finds no keyword counter of any kind.
    pub(super) fn next_counter_ts(&mut self, from: u64, mask: u64) -> Option<u32> {
        if !self.keyword_cells || mask == 0 {
            return None;
        }
        let pool = self.f.counter_spill;
        let mut any = false;
        let mut best: Option<u32> = None;
        for si in derive::members(self.sets.get(..self.words).unwrap_or(&[])) {
            let Some(s) = self.f.slots.get(si) else {
                continue;
            };
            slot_counters(pool, s.spill, &mut any, |stamp, bit| {
                if u64::from(stamp) >= from && bit & mask != 0 {
                    best = Some(best.map_or(stamp, |cur| cur.min(stamp)));
                }
            });
        }
        self.keyword_cells = any;
        best
    }
}
