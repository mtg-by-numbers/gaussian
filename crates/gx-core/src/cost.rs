//! `gx-core::cost`: cost totals and payment order (CR 601.2f to h, 118).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The total cost (CR 601.2f): the base (the mana cost, or the chosen
//! alternative cost, CR 118.9), plus additional costs (118.8), plus
//! increases, minus reductions (118.7). A coloured reduction beyond the
//! coloured pips of its type reduces generic (118.7c); a `{C}` reduction
//! beyond the `{C}` pips is lost (118.7d); a generic reduction
//! touches only generic and never `{S}` (118.7a, 107.4h). Computed once and
//! locked into the `Cast` frame's cost plan.

use gx_prog::spell::{GENERIC, Pips, SNOW};

/// The `{C}` lane of [`Pips`]: the five coloured lanes come before it.
const COLOURLESS: usize = 5;

fn add(a: &mut Pips, b: &Pips) {
    for (x, y) in a.iter_mut().zip(b) {
        *x = x.saturating_add(*y);
    }
}

/// The locked total of `base` plus `additional` and `increase`, less
/// `reduce` (CR 601.2f, 118.7). `reduce[SNOW]` is ignored: no reduction
/// lowers a snow pip (107.4h).
pub fn total(base: &Pips, additional: &[Pips], increase: &Pips, reduce: &Pips) -> Pips {
    let mut t = *base;
    for a in additional {
        add(&mut t, a);
    }
    add(&mut t, increase);
    let mut extra = 0u8;
    for (ty, r) in reduce.iter().enumerate().take(SNOW) {
        if let Some(p) = t.get_mut(ty) {
            let n = (*p).min(*r);
            *p -= n;
            // Only a coloured surplus reduces generic (118.7c, 118.7d).
            if ty < COLOURLESS {
                extra = extra.saturating_add(r - n);
            }
        }
    }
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
