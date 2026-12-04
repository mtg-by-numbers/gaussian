//! `gx-prog::filter::x`: atoms that compare against the announced X
//! ([`cmp::X`], CR 107.3a, 601.2b), read through [`FilterCx::x`].

use super::{Filter, FilterCx, cmp};

/// [`FilterCx::x`] of a spell not yet announced (a castability check before
/// CR 601.2b): every [`cmp::X`] atom holds, since some X may make it.
pub const X_UNANNOUNCED: i16 = i16::MIN;

impl Filter {
    /// Whether an atom compares against the announced X, so [`FilterCx::x`]
    /// must be filled (CR 107.3a): a filter with no atom pays one compare.
    pub fn reads_x(&self) -> bool {
        self.atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .any(|a| a.cmp & cmp::X != 0)
    }
}

/// The comparison code and right side of an atom with code `code` and
/// constant `k`: an X atom's right side is the announced X plus `k`
/// (CR 107.3a); `None` when X is not announced yet, where the atom holds.
#[inline]
pub(super) fn side(code: u8, k: i16, cx: &FilterCx) -> Option<(u8, i16)> {
    if code & cmp::X == 0 {
        return Some((code, k));
    }
    if cx.x == X_UNANNOUNCED {
        return None;
    }
    Some((code & !cmp::X, k.saturating_add(cx.x)))
}
