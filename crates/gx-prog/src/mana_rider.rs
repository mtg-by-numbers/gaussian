//! `gx-prog::mana_rider`: class-byte encoding of rider mana units (CR 106.6,
//! 601.2h, 400.7, 611.2c, 702.10, 205.3).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Bit 7 of a mana unit's class byte: marks a rider unit (CR 106.6).
pub const RIDER: u8 = 0x80;
/// Bit 6: granted haste lasts while on the battlefield (else until end of turn).
pub const INDEFINITE: u8 = 0x40;
/// Low 6 bits: `0` = any creature spell, `1 + k` = `Program::mana_subtypes()[k]`.
pub const SUB_MASK: u8 = 0x3F;

/// Whether class byte `c` names a rider mana unit (bit 7 set).
#[inline]
pub const fn is_rider(c: u8) -> bool {
    c & RIDER != 0
}

/// Encodes a rider class byte from `(indefinite, sub)`.
#[inline]
pub const fn class(indefinite: bool, sub: u8) -> u8 {
    RIDER | if indefinite { INDEFINITE } else { 0 } | (sub & SUB_MASK)
}

/// Decodes a class byte into `(indefinite, sub)` when bit 7 is set.
#[inline]
pub const fn decode(c: u8) -> Option<(bool, u8)> {
    if c & RIDER == 0 {
        None
    } else {
        Some((c & INDEFINITE != 0, c & SUB_MASK))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_encoding() {
        for c in 0..128u8 {
            assert!(!is_rider(c) && decode(c).is_none());
        }
        for indefinite in [false, true] {
            for sub in 0..=SUB_MASK {
                let c = class(indefinite, sub);
                assert!(is_rider(c) && decode(c) == Some((indefinite, sub)));
            }
        }
        assert_eq!(
            (class(false, 0), class(true, 0), class(true, 63)),
            (0x80, 0xC0, 0xFF)
        );
    }
}
