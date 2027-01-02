//! `gx-prog::keyword_set`: the keywords that one object has because others have them ("the same is
//! true for ...", CR 113.10, 613.1f), as a part names them and as an effect keeps what it found.
//!
//! A static ability names its set and its list in one word: the list in the 48 keyword bits, then
//! [`COUNTER_SHIFT`] and [`EXILED`]. An effect finds the keywords once, as it is made (CR 611.2c),
//! and its record keeps them in 32 bits, which its parts share: a part's `ext` is where its own bits
//! start. The part of the plain keywords has a bit for each keyword of its list, in order; one of a
//! keyword with a quality has the byte of that quality. A quality that doesn't fit beside another
//! ([`MORE`]) is an effect of its own.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Keywords of a set").

use crate::op::d02_ir_program_filters::signature_keywords as kw;

/// The keywords with a quality of their own: a list that names one means it with every quality.
pub const QUALITIES: u64 = kw::LANDWALK | kw::HEXPROOF_FROM | kw::PROTECTION;

/// Where a part's argument holds the byte of a quality: the byte landwalk, "hexproof from" and
/// protection share (`gx_view::chars::LANDWALK_ARG`).
pub const BYTE: u32 = 48;

/// Where a static's word holds the kind of a counter that each card of the set has, 0 for none.
pub const COUNTER_SHIFT: u32 = 48;

/// Set in a static's word when the set is creature cards in exile, not in all graveyards.
pub const EXILED: u64 = 1 << 56;

/// Set in a static's word when the set is the cards exiled with its source (CR 607.2a), of any type: the
/// byte at [`COUNTER_SHIFT`] is then the number of the link.
pub const LINKED: u64 = 1 << 57;

/// Set in a static's word when protection in the list means protection from a colour only (W/U/B/R/G,
/// bits 0..5), not protection from everything or filtered protection (CR 702.16a).
pub const PROT_COLOUR_ONLY: u64 = 1 << 58;

/// Set in a static's word when the set is creatures on the battlefield controlled by opponents (CR 613.1f).
pub const BATTLEFIELD_OPP: u64 = 1 << 59;

/// Set with [`BATTLEFIELD_OPP`] when permanents sharing the source's printed name are excluded.
pub const EXCLUDE_OWN_NAME: u64 = 1 << 60;

/// The `ext` of a part whose record keeps one quality alone: the two bytes of an argument from
/// [`BYTE`] on, and [`MORE_PROTECTION`] or [`MORE_HEXPROOF`].
pub const MORE: u16 = 0xFF;

/// The bit of a [`MORE`] record's word that says protection, not landwalk.
pub const MORE_PROTECTION: u32 = 1 << 16;

/// The bit of a [`MORE`] record's word that says "hexproof from" a card type (CR 702.11d).
pub const MORE_HEXPROOF: u32 = 1 << 17;

/// The bits of `bits` that `list` names, packed from the lowest one of `list` on.
pub fn pack(list: u64, bits: u64) -> u32 {
    let (mut list, mut out, mut at) = (list, 0, 0);
    while list != 0 && at < 32 {
        let low = list.isolate_lowest_one();
        out |= u32::from(bits & low != 0) << at;
        list ^= low;
        at += 1;
    }
    out
}

/// The bits of `list` that `word` names: [`pack`] read back.
pub fn unpack(list: u64, word: u32) -> u64 {
    let (mut list, mut out, mut at) = (list, 0, 0);
    while list != 0 && at < 32 {
        let low = list.isolate_lowest_one();
        if word >> at & 1 != 0 {
            out |= low;
        }
        list ^= low;
        at += 1;
    }
    out
}

/// The argument of the part `(arg, ext)` as the record that keeps `word` applies it.
pub fn given(arg: u64, ext: u16, word: u32) -> u64 {
    if ext == MORE {
        let of = if word & MORE_PROTECTION != 0 {
            kw::PROTECTION
        } else if word & MORE_HEXPROOF != 0 {
            kw::HEXPROOF_FROM
        } else {
            kw::LANDWALK
        };
        let quality = u64::from(word & 0xFFFF);
        return if quality == 0 {
            0
        } else {
            of | quality << BYTE
        };
    }
    let word = word.checked_shr(u32::from(ext)).unwrap_or(0);
    if arg & QUALITIES == 0 {
        return unpack(arg, word);
    }
    match word & 0xFF {
        0 => 0,
        byte => arg | u64::from(byte) << BYTE,
    }
}

/// The two registers of a record that keep `word`, and the word they keep.
pub const fn regs(word: u32) -> [i16; 2] {
    [word as u16 as i16, (word >> 16) as u16 as i16]
}

/// The word that the registers `regs` of a record keep.
pub const fn word([lo, hi]: [i16; 2]) -> u32 {
    lo as u16 as u32 | (hi as u16 as u32) << 16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_packed_comes_back() {
        let list = kw::FLYING | kw::HASTE | kw::VIGILANCE | kw::MENACE;
        for some in [0, kw::HASTE, kw::FLYING | kw::MENACE, list] {
            assert_eq!(unpack(list, pack(list, some | kw::DEFENDER)), some);
            assert_eq!(given(list, 0, word(regs(pack(list, some)))), some);
        }
        assert_eq!(
            given(kw::LANDWALK, 4, 0x15 << 4),
            kw::LANDWALK | 0x15 << BYTE
        );
        assert_eq!(given(kw::PROTECTION, 8, 0xFF), 0);
        let id = given(0, MORE, MORE_PROTECTION | 0x0940);
        assert_eq!(id, kw::PROTECTION | 0x0940 << BYTE);
        let artifact = given(0, MORE, MORE_HEXPROOF | 0x0300);
        assert_eq!(artifact, kw::HEXPROOF_FROM | 0x0300 << BYTE);
        assert_eq!(given(0, MORE, 0), 0);
    }
}
