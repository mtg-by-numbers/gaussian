//! `gx-prog::op::choose`: operand codecs for `CHOOSE_OBJS`, `CHOOSE_HAND`,
//! and multi-pick `CHOOSE_VALUE` option choices.
//!
//! For `CHOOSE_OBJS` and `CHOOSE_HAND` (32-bit): bits `0..7` `seat` (`0..7`),
//! `8..15` `min`, `16..23` `max` (`255` clamped per CR 609.3; `0` skips
//! without suspending), `24..31` `mode` (for `choose_objs::HAND`, bits
//! `28..30` hold `hand_owner` `0..7`).
//!
//! For multi-pick `CHOOSE_VALUE` option choices (16-bit, [`choose_option`]):
//! shares `OPTION_BASE` (`0x0100`) and `OPTION_LIVE` (`0x0200`) with single-pick
//! options and sets `MULTI` (`0x0400`) to pick `min..=max` of `n` numbered
//! options, delivering a bitmask (`1 << i` per chosen option `i`).

/// 32-bit operand codec for `CHOOSE_OBJS` (CR 608.2d, 609.3, 609.7a, 701.9a, 701.34a).
pub mod choose_objs {
    pub const PLAIN: u8 = 0;
    pub const COUNTERS: u8 = 1;
    pub const SOURCE: u8 = 2;
    pub const HAND: u8 = 3;
    /// The cards of one seat's hand or graveyard, `owner` as for [`HAND`]
    /// (CR 608.2d, 400.3).
    pub const HAND_GRAVE: u8 = 4;
    /// A fixed-object "unless" sacrifice payment (`pay_object`, CR 118.12):
    /// native `PLAIN` choice over that object, marked for canonical `UNLESS`.
    pub const PAY_UNLESS: u8 = 5;
    /// A fixed-object optional sacrifice payment with no consequence on
    /// declining (`pay_object`, CR 608.2d): native `PLAIN` choice, marked for
    /// canonical `YES` / `NO`.
    pub const PAY_MAY: u8 = 6;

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
    /// From `min` to `max` of the objects of set register `reg`, in any zone
    /// (CR 608.2d): the pick replaces the register.
    pub const AMONG: u8 = 4;
    /// `CHOOSE_RANDOM` only: one player among the seats of the mask in bits 0 to 7
    /// (CR 102.3, 608.2c); `dst` is the seat.
    pub const SEATS: u8 = 5;

    pub const fn pack(min: u8, max: u8, mode: u8) -> u32 {
        ((min as u32) << 8) | ((max as u32) << 16) | ((mode as u32) << 24)
    }
    pub const fn unpack(s: u32) -> (u8, u8, u8, u8) {
        (s as u8, (s >> 8) as u8, (s >> 16) as u8, (s >> 24) as u8)
    }
}

/// 16-bit choice-slot immediate codec for multi-pick `CHOOSE_VALUE` option
/// choices (CR 608.2d, 700.2): choose `min` to `max` of `n` numbered options
/// (`0..n`), with chosen options removed from the list and `DONE` offered once
/// `min` picks are made. Delivers a bitmask (`1 << i` per chosen option `i`)
/// into `dst`.
///
/// Bit layout:
/// - bits `0..=3`: `n` (`2..=OPTION_MAX`)
/// - bits `4..=7`: `min` (`0..=max`)
/// - bit `8`: [`OPTION_BASE`](super::super::OPTION_BASE) (`0x0100`)
/// - bit `9`: [`OPTION_LIVE`](super::super::OPTION_LIVE) (`0x0200`, optional)
/// - bit `10`: [`MULTI`] (`0x0400`)
/// - bits `11..=14`: `max` (`1..=n`)
/// - bit `15`: reserved (must be 0)
pub mod choose_option {
    use super::super::{OPTION_BASE, OPTION_LIVE, OPTION_MAX};

    /// Bit 10 of `CHOOSE_VALUE`'s choice immediate: multi-pick option set.
    pub const MULTI: u16 = 0x0400;

    /// Packs `(n, min, max)` into a multi-pick `CHOOSE_VALUE` choice immediate.
    /// Combine with `| OPTION_LIVE` when a departed chooser skips instead of
    /// passing on (CR 800.4g).
    pub const fn pack(n: u8, min: u8, max: u8) -> u16 {
        OPTION_BASE
            | MULTI
            | (n as u16 & 0x0F)
            | ((min as u16 & 0x0F) << 4)
            | ((max as u16 & 0x0F) << 11)
    }

    /// Unpacks a multi-pick `CHOOSE_VALUE` choice immediate into
    /// `(n, min, max, live_only)`, or `None` if malformed or out of range.
    pub const fn unpack(imm: u16) -> Option<(u8, u8, u8, bool)> {
        if imm & (OPTION_BASE | MULTI | 0x8000) != OPTION_BASE | MULTI {
            return None;
        }
        let n = (imm & 0x0F) as u8;
        let min = ((imm >> 4) & 0x0F) as u8;
        let max = ((imm >> 11) & 0x0F) as u8;
        let live_only = imm & OPTION_LIVE != 0;
        if n < 2 || (n as u16) > OPTION_MAX || max == 0 || min > max || max > n {
            return None;
        }
        Some((n, min, max, live_only))
    }
}

#[cfg(test)]
mod tests {
    use super::super::OPTION_LIVE;
    use super::{choose_hand as ch, choose_objs as co, choose_option as cop};

    #[test]
    fn codec_round_trips() {
        for s in 0..8u8 {
            for (lo, hi, m) in [
                (0, 0, 0),
                (0, 254, 0),
                (0, 255, 1),
                (1, 1, 2),
                (0, 1, co::PAY_UNLESS),
                (0, 1, co::PAY_MAY),
            ] {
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
            for m in [ch::HAND, ch::GRAVE, ch::SET, ch::PILE, ch::AMONG] {
                assert_eq!(
                    ch::unpack(u32::from(s) + ch::pack(1, 254, m)),
                    (s, 1, 254, m)
                );
            }
        }
        for (n, lo, hi) in [(2, 0, 1), (5, 1, 5), (5, 0, 5), (4, 2, 3), (8, 1, 8)] {
            assert_eq!(cop::unpack(cop::pack(n, lo, hi)), Some((n, lo, hi, false)));
            assert_eq!(
                cop::unpack(cop::pack(n, lo, hi) | OPTION_LIVE),
                Some((n, lo, hi, true))
            );
        }
        for bad in [
            cop::pack(1, 1, 1),
            cop::pack(9, 1, 5),
            cop::pack(5, 0, 0),
            cop::pack(5, 3, 2),
            cop::pack(3, 1, 4),
            cop::pack(5, 1, 5) | 0x8000,
            cop::MULTI | 5 | (1 << 4) | (5 << 11),
        ] {
            assert_eq!(cop::unpack(bad), None, "bad imm {bad:#x}");
        }
    }
}
