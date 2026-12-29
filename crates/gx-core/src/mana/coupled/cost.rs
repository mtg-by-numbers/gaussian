//! `gx-core::mana::coupled::cost`: which units may pay a mana ability's own
//! cost (CR 106.6, 605.1a, 601.2g, 702.51a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::mana;

/// The type nibble of a multi-unit alternative's key that marks a tap-pay unit
/// (convoke, improvise): a creature or artifact tapped pays the spell's own
/// cost and never a mana ability's (CR 702.51a, 702.126a, 601.2g). The type of
/// such a key is otherwise unused, and no cell has a type this high. A
/// flexible bucket marks its tap-pay units with `flex::TAP` instead.
const TAP_PAY_TYPE: u8 = 8;

/// The key of a multi-unit alternative that is a tap-pay unit with attribute
/// nibble `attr`.
pub(crate) const fn tap_pay_key(attr: u8) -> u16 {
    mana::key(0, TAP_PAY_TYPE, attr)
}

/// Whether `key` is one that [`tap_pay_key`] made.
pub(crate) const fn is_tap_pay(key: u16) -> bool {
    mana::ty(key) == TAP_PAY_TYPE
}

/// The forfeited word of a source's tap-pay unit, one `Multi` alternative of
/// key [`tap_pay_key`]`(attr)` and `mask`: a coupled ability that taps the
/// source takes it out (CR 702.126a, 605.3a). Its bits `24..32` are the mask,
/// which no cell word has.
pub(crate) fn tap_forfeit(attr: u8, mask: u8) -> u32 {
    u32::from(tap_pay_key(attr)) | 1 << 16 | u32::from(mask) << 24
}

/// Whether a tap-pay unit (`tap`) is refused as the payment of a mana ability's
/// cost: always, convoke and improvise paying the spell's own cost only
/// (engine point `convoke-pays-mana-ability-cost`: wrong, they pay it too).
pub(crate) fn refuses(tap: bool) -> bool {
    tap && !gx_state::mutant::on("convoke-pays-mana-ability-cost")
}

/// Whether a unit of `key` may pay the cost of a mana ability whose source
/// admits the classes `mask` as an ability (CR 106.6, 605.1a): an unrestricted
/// unit does, and so does one restricted to a use the source's ability meets,
/// the abilities of any source, of its card types or of its creature types
/// (a changeling has every one, CR 702.73a), since the cost is an ability's.
/// A unit with a rider (class 128 and up) has no restriction and pays it, as
/// [`crate::mana::admits`] reads it (#6402). A unit for spells only pays none:
/// the search only refuses. [`COST_ADMIT`] is the mask of a source nothing is
/// known of.
pub(crate) fn pays_cost(key: u16, mask: u128) -> bool {
    if refuses(is_tap_pay(key)) {
        return false;
    }
    let c = super::super::typed::class_or_max(key);
    let mask = if gx_state::mutant::on("coupled-cost-skips-ability-mana") {
        0
    } else {
        mask
    };
    c == 0
        || (c < 128 && mask >> c & 1 != 0)
        || super::super::rider::is_rider(super::super::typed::kind(key))
            && !gx_state::mutant::on("coupled-cost-refuses-rider-mana")
}

/// The `admit` mask of a mana ability's cost: the classes [`pays_cost`] lets
/// pay beside the unrestricted units.
pub const COST_ADMIT: u128 = {
    let (mut m, mut c) = (0u128, 1u32);
    while c < 64 {
        if c & 7 == 1 {
            m |= 1 << c;
        }
        c += 1;
    }
    m
};

/// The card-type classes (1 to 63) whose ability use is among `uses` (bit `c`
/// for use code `c`): the class of spell use `s` and ability use `c` is
/// `s << 3 | c`, so each code is one column of eight.
pub(super) fn use_classes(uses: u8) -> u64 {
    (0..8).fold(0u64, |m, c| {
        m | (u64::from(uses >> c & 1) * (0x0101_0101_0101_0101 << c))
    })
}
