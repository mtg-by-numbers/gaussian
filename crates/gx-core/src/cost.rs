//! `gx-core::cost`: cost totals and payment order (CR 601.2f to h, 118).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The total cost (CR 601.2f): the base (the mana cost, or the chosen
//! alternative cost, CR 118.9), plus additional costs (118.8), plus
//! increases, minus reductions (118.7). A coloured reduction beyond the
//! coloured pips of its type reduces generic (118.7c), as does a `{C}`
//! reduction beyond the `{C}` pips (118.7d) and a snow reduction (118.7g); a
//! generic reduction touches only generic and never `{S}` (118.7a, 107.4h). Computed once and
//! locked into the `Cast` frame's cost plan.

use gx_prog::spell::{GENERIC, Pips, SNOW};

/// A pip vector whose generic lane is `u16` (CR 107.3a, 601.2f).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct WidePips {
    /// Non-generic pip counts `W, U, B, R, G, C, S`.
    pub typed: [u8; 7],
    /// Generic pip count (`0..=u16::MAX`).
    pub generic: u16,
}

/// A cost's pip counts: byte-lane [`Pips`] or 16-bit-generic [`WidePips`].
pub trait PipCost {
    /// Narrows to [`Pips`] when `generic <= u8::MAX`.
    fn as_pips(&self) -> Option<Pips>;
    /// Widens `self` to [`WidePips`].
    fn wide(&self) -> WidePips;
}
impl PipCost for Pips {
    #[inline(always)]
    fn as_pips(&self) -> Option<Pips> {
        Some(*self)
    }
    #[inline(always)]
    fn wide(&self) -> WidePips {
        WidePips::with_generic(*self, u16::from(self[GENERIC]))
    }
}
impl PipCost for WidePips {
    #[inline(always)]
    fn as_pips(&self) -> Option<Pips> {
        (self.generic <= 255).then(|| self.saturating_pips())
    }
    #[inline(always)]
    fn wide(&self) -> WidePips {
        *self
    }
}

impl WidePips {
    /// `p`'s typed lanes paired with a 16-bit generic count.
    #[inline]
    pub const fn with_generic(p: Pips, generic: u16) -> Self {
        let [w, u, b, r, g, c, s, _] = p;
        Self {
            typed: [w, u, b, r, g, c, s],
            generic,
        }
    }
    /// Decodes a 9-byte `PLAN..PLAN + 9` slice.
    #[inline]
    pub fn from_slice(s: Option<&[u8]>) -> Option<Self> {
        let &[w, u, b, r, g, c, s, lo, hi] = s? else {
            return None;
        };
        Some(Self::with_generic(
            [w, u, b, r, g, c, s, 0],
            u16::from_le_bytes([lo, hi]),
        ))
    }
    /// Encodes into `PLAN..PLAN + 8` (`u64`) and `PLAN + 8` (`u8`).
    #[inline]
    pub const fn to_frame_bytes(self) -> (u64, u8) {
        let [w, u, b, r, g, c, s] = self.typed;
        let lo = [w, u, b, r, g, c, s, self.generic as u8];
        (u64::from_le_bytes(lo), (self.generic >> 8) as u8)
    }
    /// Count of pip index `pip` (`0..7` typed/snow, `7` generic).
    #[inline]
    pub fn count(&self, pip: usize) -> u16 {
        let fb = if pip == GENERIC { self.generic } else { 0 };
        self.typed.get(pip).map_or(fb, |&n| u16::from(n))
    }
    /// Narrows to [`Pips`], saturating `generic` at `u8::MAX`.
    #[inline]
    pub fn saturating_pips(&self) -> Pips {
        let [w, u, b, r, g, c, s] = self.typed;
        [w, u, b, r, g, c, s, self.generic.min(255) as u8]
    }
}

/// [`total`] over a 16-bit generic lane (CR 107.3a, 601.2f, 118.7); `None` if
/// the net generic total after reductions exceeds `u16::MAX`.
pub fn total_wide(base: &WidePips, addl: &[Pips], inc: &Pips, red: &Pips) -> Option<WidePips> {
    let [w, u, b, r, g, c, s] = base.typed;
    let mut t = [w, u, b, r, g, c, s, 0];
    let mut generic = u32::from(base.generic);
    for a in addl {
        add(&mut t, a);
        generic += u32::from(a[GENERIC]);
    }
    add(&mut t, inc);
    generic += u32::from(inc[GENERIC]);
    if *red != [0; 8] {
        let mut extra = u32::from(red[SNOW]);
        for (p, &r) in t.iter_mut().take(SNOW).zip(red) {
            let n = (*p).min(r);
            *p -= n;
            extra += u32::from(r - n);
        }
        generic = generic.saturating_sub(u32::from(red[GENERIC]) + extra);
    }
    u16::try_from(generic)
        .ok()
        .map(|g| WidePips::with_generic(t, g))
}

fn add(a: &mut Pips, b: &Pips) {
    for (x, y) in a.iter_mut().zip(b) {
        *x = x.saturating_add(*y);
    }
}

/// The locked total of `base` plus `additional` and `increase`, less
/// `reduce` (CR 601.2f, 118.7). `reduce[SNOW]` lowers generic only (118.7g):
/// no reduction lowers a snow pip (107.4h).
pub fn total(base: &Pips, additional: &[Pips], increase: &Pips, reduce: &Pips) -> Pips {
    let mut t = *base;
    for a in additional {
        add(&mut t, a);
    }
    add(&mut t, increase);
    // No reduction (every listing of a program with no cost modifier): the
    // lanes below would each subtract zero, so the sum is the total.
    if *reduce == [0; 8] {
        return t;
    }
    let mut extra = 0u8;
    for (ty, r) in reduce.iter().enumerate().take(SNOW) {
        if let Some(p) = t.get_mut(ty) {
            let n = (*p).min(*r);
            *p -= n;
            // A coloured or {C} surplus reduces generic (118.7c, 118.7d).
            extra = extra.saturating_add(r - n);
        }
    }
    // A snow reduction lowers generic by that much (118.7g).
    extra = extra.saturating_add(reduce.get(SNOW).copied().unwrap_or(0));
    let g = reduce
        .get(GENERIC)
        .copied()
        .unwrap_or(0)
        .saturating_add(extra);
    if let Some(p) = t.get_mut(GENERIC) {
        *p = p.saturating_sub(g);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `{C}` lane of [`Pips`]: the five coloured lanes come before it.
    const C: usize = 5;

    fn pips(set: &[(usize, u8)]) -> Pips {
        let mut p: Pips = [0; 8];
        for &(i, n) in set {
            p[i] = n;
        }
        p
    }

    #[test]
    fn colourless_reduction_past_the_colourless_pips_reduces_generic() {
        // 118.7d: {3}{C} less {C}{C}{C} leaves no {C} and {1}.
        let t = total(
            &pips(&[(GENERIC, 3), (C, 1)]),
            &[],
            &[0; 8],
            &pips(&[(C, 3)]),
        );
        assert_eq!((t[C], t[GENERIC]), (0, 1));
    }

    #[test]
    fn snow_reduction_reduces_generic_only() {
        // 118.7g: {3}{S} less {S}{S} is {1}{S}.
        let t = total(
            &pips(&[(GENERIC, 3), (SNOW, 1)]),
            &[],
            &[0; 8],
            &pips(&[(SNOW, 2)]),
        );
        assert_eq!((t[SNOW], t[GENERIC]), (1, 1));
    }

    #[test]
    fn wide_pips_round_trip_and_total_wide() {
        let w = WidePips::with_generic(pips(&[(1, 2)]), 1198);
        let (lo, hi) = w.to_frame_bytes();
        let lo = lo.to_le_bytes();
        assert_eq!(
            WidePips::with_generic(lo, u16::from_le_bytes([lo[7], hi])),
            w
        );
        let t = total_wide(&w, &[], &[0; 8], &pips(&[(1, 3), (SNOW, 1), (GENERIC, 4)])).unwrap();
        assert_eq!((t.typed[1], t.generic), (0, 1192));
        let max = WidePips::with_generic([0; 8], u16::MAX);
        assert!(total_wide(&max, &[], &pips(&[(GENERIC, 1)]), &[0; 8]).is_none());
    }
}
