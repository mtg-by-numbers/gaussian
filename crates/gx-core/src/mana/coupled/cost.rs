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

/// Whether a tap-pay unit (`tap`) is refused as the payment of a mana ability's
/// cost: always, convoke and improvise paying the spell's own cost only
/// (engine point `convoke-pays-mana-ability-cost`: wrong, they pay it too).
pub(crate) fn refuses(tap: bool) -> bool {
    tap && !gx_state::mutant::on("convoke-pays-mana-ability-cost")
}

/// Whether a unit of `key` may pay a mana ability's cost (CR 106.6, 605.1a):
/// an unrestricted unit does, and so does one that may be spent on any
/// activated ability (ability use `Any`, [`admit`](crate::control::admit)
/// class code `c & 7 == 1`), since the cost is an ability's. A unit for spells
/// only, or for the abilities of one kind of source, pays none: the search
/// only refuses.
pub(crate) fn pays_cost(key: u16) -> bool {
    if refuses(mana::ty(key) == TAP_PAY_TYPE) {
        return false;
    }
    let c = super::super::typed::class_or_max(key);
    c == 0 || (c < 64 && c & 7 == 1 && !gx_state::mutant::on("coupled-cost-skips-ability-mana"))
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
