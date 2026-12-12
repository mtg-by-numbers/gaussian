//! Rules effects in the signature (CR 613.11): the flags byte's four rule
//! bits, the spare byte's "does not untap" bit (CR 502.3) and its two block
//! requirements an effect sets on an attacker (CR 509.1c, 611.2c).

use super::sig::{field, of as sig_of};
use super::{ch_flag, get, sig};
use crate::ce::part::Part;
use crate::derive::View;
use gx_state::store::d06_layers::ChEntry;

/// Applies one `Op::Rule` part to `x`; `s` is its signature word. A part may
/// name the flags byte or the spare byte.
pub(super) fn apply(p: &Part, x: &mut ChEntry, s: &mut u128) {
    let a = p.arg as u8;
    x.flags |= (a << ch_flag::RULE_SHIFT) & ch_flag::RULE_BITS;
    let spare = (a >> ch_flag::RULE_SPARE_SHIFT) & ch_flag::spare::ALL;
    if spare != 0 {
        *s |= u128::from(spare) << sig::SPARE;
    }
}

/// The block requirements effects set on `e`, as [`ch_flag::spare`] bits
/// (CR 509.1c). A printed requirement is a combat check, not a bit here.
pub fn block_reqs(e: &ChEntry) -> u8 {
    field(sig_of(e), sig::SPARE, 8) as u8 & ch_flag::spare::BLOCK_REQS
}

/// Whether the object does not untap during its controller's untap step
/// (CR 502.3): bit 0 of the signature's spare byte.
pub fn cant_untap(v: &View<'_>, slot: usize) -> bool {
    get(v, slot)
        .is_some_and(|e| field(sig_of(&e), sig::SPARE, 8) as u8 & ch_flag::spare::CANT_UNTAP != 0)
}
