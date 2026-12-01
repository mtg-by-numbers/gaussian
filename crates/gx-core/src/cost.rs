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
}
