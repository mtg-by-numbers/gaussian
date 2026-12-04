//! `gx-prog::filter::x`: atoms that compare against an operand value
//! ([`cmp::OPND0`], [`cmp::OPND1`], CR 107.3a, 601.2b), read through
//! [`FilterCx::x`] and [`FilterCx::x1`].

use super::{Filter, FilterCx, cmp};

/// [`FilterCx::x`] of a spell not yet announced (a castability check before
/// CR 601.2b): every operand atom holds, since some X may make it.
pub const X_UNANNOUNCED: i16 = i16::MIN;

impl Filter {
    /// Whether an atom compares against the announced X, so [`FilterCx::x`]
    /// must be filled (CR 107.3a): a filter with no atom pays one compare.
    pub const fn reads_x(&self) -> bool {
        self.needs & super::needs::X != 0
    }
}

/// The comparison code and right side of an atom with code `code` and
/// constant `k`: an operand atom's right side is the operand's value plus `k`
/// (CR 107.3a); `None` when the value is not known yet, where the atom holds.
#[inline]
pub(super) fn side(code: u8, k: i16, cx: &FilterCx) -> Option<(u8, i16)> {
    if code & cmp::OPND_MASK == 0 {
        return Some((code, k));
    }
    let v = if code & cmp::OPND1 != 0 { cx.x1 } else { cx.x };
    if v == X_UNANNOUNCED {
        return None;
    }
    Some((code & !cmp::OPND_MASK, k.saturating_add(v)))
}
