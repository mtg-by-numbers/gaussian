//! `gx-prog::op::choose`: 32-bit operand codecs for `CHOOSE_OBJS` and `CHOOSE_HAND`.
//!
//! Bits `0..7` `seat` (`0..7`), `8..15` `min`, `16..23` `max` (`255` clamped per CR 609.3;
//! `0` skips without suspending), `24..31` `mode` (for `choose_objs::HAND`, bits `28..30`
//! hold `hand_owner` `0..7`).

/// 32-bit operand codec for `CHOOSE_OBJS` (CR 608.2d, 609.3, 609.7a, 701.9a, 701.34a).
pub mod choose_objs {
    pub const PLAIN: u8 = 0;
    pub const COUNTERS: u8 = 1;
    pub const SOURCE: u8 = 2;
    pub const HAND: u8 = 3;
    /// The cards of one seat's hand or graveyard, `owner` as for [`HAND`]
    /// (CR 608.2d, 400.3).
    pub const HAND_GRAVE: u8 = 4;

    pub const fn pack(min: u8, max: u8, mode: u8) -> u32 {
        ((min as u32) << 8) | ((max as u32) << 16) | (((mode & 0x0F) as u32) << 24)
    }
    pub const fn pack_hand(min: u8, max: u8, owner: u8) -> u32 {
        pack(min, max, HAND) | (((owner & 0x07) as u32) << 28)
    }
    pub const fn unpack(s: u32) -> (u8, u8, u8, u8, u8) {
        (
            s as u8,
            (s >> 8) as u8,
            (s >> 16) as u8,
            ((s >> 24) & 0x0F) as u8,
            ((s >> 28) & 0x07) as u8,
        )
    }
}

/// 32-bit operand codec for `CHOOSE_HAND` (CR 608.2d, 609.3, 400.3).
pub mod choose_hand {
    pub const HAND: u8 = 0;
    pub const GRAVE: u8 = 1;
    pub const SET: u8 = 2;
    /// Any number of the objects of set register `reg`, in any zone, as one pile
    /// (CR 700.3): the pick replaces the register.
    pub const PILE: u8 = 3;

    pub const fn pack(min: u8, max: u8, mode: u8) -> u32 {
        ((min as u32) << 8) | ((max as u32) << 16) | ((mode as u32) << 24)
    }
    pub const fn unpack(s: u32) -> (u8, u8, u8, u8) {
        (s as u8, (s >> 8) as u8, (s >> 16) as u8, (s >> 24) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::{choose_hand as ch, choose_objs as co};

    #[test]
    fn codec_round_trips() {
        for s in 0..8u8 {
            for (lo, hi, m) in [(0, 0, 0), (0, 254, 0), (0, 255, 1), (1, 1, 2)] {
                assert_eq!(
                    co::unpack(u32::from(s) + co::pack(lo, hi, m)),
                    (s, lo, hi, m, 0)
                );
            }
            for o in 0..8u8 {
                assert_eq!(
                    co::unpack(u32::from(s) + co::pack_hand(2, 2, o)),
                    (s, 2, 2, co::HAND, o)
                );
            }
            for m in [ch::HAND, ch::GRAVE, ch::SET, ch::PILE] {
                assert_eq!(
                    ch::unpack(u32::from(s) + ch::pack(1, 254, m)),
                    (s, 1, 254, m)
                );
            }
        }
    }
}
