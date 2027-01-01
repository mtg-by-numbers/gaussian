//! Rules effects in the signature (CR 613.11): the flags byte's four rule
//! bits, the spare byte's "does not untap" bit (CR 502.3) and its two block
//! requirements an effect sets on an attacker (CR 509.1c, 611.2c).

use super::sig::{field, of as sig_of};
use super::{ch_flag, sig};
use crate::ce::part::Part;
use crate::derive::View;
use gx_state::store::d06_layers::ChEntry;

/// Applies one `Op::Rule` part to `x`; `s` is its signature word. A part may
/// name the flags byte or the spare byte.
pub(super) fn apply(p: &Part, x: &mut ChEntry, s: &mut u128) {
    let a = p.arg as u16;
    x.flags |= ((a << ch_flag::RULE_SHIFT) as u8) & ch_flag::RULE_BITS;
    let spare = ((a >> ch_flag::RULE_SPARE_SHIFT) as u8) & ch_flag::spare::ALL;
    if spare != 0 {
        *s |= u128::from(spare) << sig::SPARE;
    }
}

/// The block requirements effects set on `e`, as [`ch_flag::spare`] bits
/// (CR 509.1c). A printed requirement is a combat check, not a bit here.
#[inline]
pub fn block_reqs(e: &ChEntry) -> u8 {
    field(sig_of(e), sig::SPARE, 8) as u8 & ch_flag::spare::BLOCK_REQS
}

/// Whether the object does not untap during its controller's untap step
/// (CR 502.3): bit 0 of the signature's spare byte.
#[inline]
pub fn cant_untap(v: &View<'_>, slot: usize) -> bool {
    spare_bit(v, slot, ch_flag::spare::CANT_UNTAP)
}

/// Whether the object's activated abilities can't be activated (CR 701.35a), those that make mana (`mana`) or the
/// others: bit 6 of the signature's spare byte, and bit 7 for mana abilities alone (CR 602.5).
#[inline]
pub fn cant_activate(v: &View<'_>, slot: usize, mana: bool) -> bool {
    use ch_flag::spare;
    let bits = if mana {
        spare::NO_MANA
    } else {
        spare::CANT_ACTIVATE
    };
    spare_bit(v, slot, bits)
}

/// Whether none of the activated abilities of an entry already read can be activated (CR 701.35a).
#[inline]
pub fn cant_activate_of(e: &ChEntry) -> bool {
    field(sig_of(e), sig::SPARE, 8) as u8 & ch_flag::spare::CANT_ACTIVATE != 0
}

/// Whether the object may attack although it has defender (CR 702.3b, 508.1a):
/// bit 3 of the signature's spare byte. The object keeps the keyword (CR 609.4).
#[inline]
pub fn ignore_defender(v: &View<'_>, slot: usize) -> bool {
    spare_bit(v, slot, ch_flag::spare::IGNORE_DEFENDER)
}

/// Whether the object assigns combat damage by its toughness (CR 510.1c):
/// bit 4 of the signature's spare byte.
#[inline]
pub fn toughness_damage(v: &View<'_>, slot: usize) -> bool {
    spare_bit(v, slot, ch_flag::spare::TOUGHNESS_DAMAGE)
}

/// Whether signature word `sig` carries the toughness-damage bit (CR 510.1c).
#[inline]
pub(super) fn toughness_bit(sig: u128) -> bool {
    field(sig, sig::SPARE, 8) as u8 & ch_flag::spare::TOUGHNESS_DAMAGE != 0
}

/// The combat damage a creature of `power` and `toughness` deals (CR 510.1a,
/// 510.1c): its toughness when `by_toughness` (a rule), else its power, never
/// below 0. The engine and the bots' estimates both read this.
#[inline]
pub fn combat_damage(power: i32, toughness: i32, by_toughness: bool) -> u32 {
    (if by_toughness { toughness } else { power }).max(0) as u32
}

/// Whether an effect says the object attacks a named player if able
/// (CR 508.1d): bit 5 of the signature's spare byte.
#[inline]
pub fn attack_player(v: &View<'_>, slot: usize) -> bool {
    spare_bit(v, slot, ch_flag::spare::ATTACK_PLAYER)
}

/// Whether `bit` of the spare byte is set on the object at `slot` (direct
/// single-byte load from `ChEntry::signature` without decoding 56 bytes).
#[inline]
fn spare_bit(v: &View<'_>, slot: usize, bit: u8) -> bool {
    if slot >= v.s {
        return false;
    }
    const SPARE_AT: usize = core::mem::offset_of!(ChEntry, signature) + (sig::SPARE as usize / 8);
    const _: () = assert!(sig::SPARE.is_multiple_of(8));
    v.chars
        .get(ChEntry::SIZE * slot + SPARE_AT)
        .is_some_and(|&b| b & bit != 0)
}
