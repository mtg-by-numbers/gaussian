//! Rules effects in the signature (CR 613.11): the flags byte's four rule
//! bits and the spare byte's "does not untap" (CR 502.3) and "all creatures
//! able to block it do so" (CR 509.1c) bits.

use super::sig::{field, of as sig_of};
use super::{ch_flag, get, sig};
use crate::ce::part::Part;
use crate::derive::View;
use gx_state::store::d06_layers::ChEntry;

/// Spare-byte rule bits carried in an `Op::Rule` part's upper nibble.
const SPARE_RULE_BITS: u8 = ch_flag::spare::CANT_UNTAP | ch_flag::spare::MUST_BE_BLOCKED_BY_ALL;

const _: () = assert!(sig::SPARE_CANT_UNTAP == sig::SPARE && sig::SPARE_LURE == sig::SPARE + 1);

/// Applies one `Op::Rule` part to `x`; `s` is its signature word. A part may
/// name the flags byte or the spare byte.
pub(super) fn apply(p: &Part, x: &mut ChEntry, s: &mut u128) {
    let a = p.arg as u8;
    x.flags |= (a << ch_flag::RULE_SHIFT) & ch_flag::RULE_BITS;
    let spare = (a >> ch_flag::RULE_SPARE_SHIFT) & SPARE_RULE_BITS;
    if spare != 0 {
        *s |= u128::from(spare) << sig::SPARE;
    }
}

/// Whether the object does not untap during its controller's untap step
/// (CR 502.3): bit 0 of the signature's spare byte.
pub fn cant_untap(v: &View<'_>, slot: usize) -> bool {
    get(v, slot)
        .is_some_and(|e| field(sig_of(&e), sig::SPARE, 8) as u8 & ch_flag::spare::CANT_UNTAP != 0)
}

/// Whether `e` carries bit 1 of the signature's spare byte ("all creatures able
/// to block it do so", CR 509.1c).
pub fn has_lure(e: &ChEntry) -> bool {
    field(sig_of(e), sig::SPARE, 8) as u8 & ch_flag::spare::MUST_BE_BLOCKED_BY_ALL != 0
}

/// Whether all creatures able to block the object do so (CR 509.1c): bit 1 of
/// the signature's spare byte.
pub fn must_be_blocked_by_all(v: &View<'_>, slot: usize) -> bool {
    get(v, slot).is_some_and(|e| has_lure(&e))
}
