//! `gx-core::mana::coupled::take`: one unit of a supply's cells, flexible
//! buckets or multi-unit sources paying one pip of a coupled source's cost
//! (CR 106.6, 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::mana;

use super::super::{FLEX, Supply, TYPE_BITS, accepts, flex, multi, type_mask};
use super::{Yields, cost, pays_cost};

/// `sup` and `avail` less one unit of node `node` that pays a pip of group `g`
/// and that `pay` admits, and whether the take put units back in a cell before
/// `node` (a multi-unit alternative's other units, [`take_multi`]): the next pip
/// of the same group then looks at every node again.
pub(super) fn take_any(
    sup: &Supply,
    avail: &Yields,
    (sn, node): (usize, usize),
    (g, pay): (usize, u128),
) -> Option<(Supply, Yields, bool)> {
    if node < sn {
        return take(sup, node, (g, pay)).map(|(s, back)| (s, *avail, back));
    }
    let (mut a, rel) = (*avail, node - sn);
    if let Some(c) = a.0.get_mut(rel) {
        let (key, n) = (mana::key_of(*c), mana::count(*c));
        if n == 0 || mana::class(key) != 0 || !accepts(g, key, type_mask(key)) {
            return None;
        }
        *c = u32::from(key) | u32::from(n - 1) << 16;
        return Some((*sup, a, false));
    }
    let e = a.1.get_mut(rel - mana::CELLS)?;
    let mask = e.1 & TYPE_BITS;
    if e.2 == 0 || mask == 0 || mana::class(e.0) != 0 || !accepts(g, e.0, mask) {
        return None;
    }
    e.2 -= 1;
    Some((*sup, a, false))
}

/// `sup` less one unit of node `node` (a cell, then a flexible bucket, then a
/// multi-unit source) that pays a pip of group `g` and that `pay` admits, or
/// None when it has none; and whether units went back to the cells.
fn take(sup: &Supply, node: usize, (g, pay): (usize, u128)) -> Option<(Supply, bool)> {
    let mut out = *sup;
    if node < mana::CELLS {
        let c = out.cells.get_mut(node)?;
        let (key, n) = (mana::key_of(*c), mana::count(*c));
        if n == 0 || !pays_cost(key, pay) || !accepts(g, key, type_mask(key)) {
            return None;
        }
        *c = u32::from(key) | u32::from(n - 1) << 16;
        return Some((out, false));
    }
    let b = node - mana::CELLS;
    let fl = usize::from(out.flex.len).min(FLEX);
    if b >= fl {
        return take_multi(&mut out, b - fl, (g, pay)).map(|back| (out, back));
    }
    let key = *out.flex.keys.get(b)?;
    let raw = *out.flex.masks.get(b)?;
    let mask = raw & TYPE_BITS;
    let n = out.flex.counts.get_mut(b)?;
    if *n == 0
        || mask == 0
        || cost::refuses(raw & flex::TAP != 0)
        || !pays_cost(key, pay)
        || !accepts(g, key, mask)
    {
        return None;
    }
    *n -= 1;
    Some((out, false))
}

/// Multi-source buckets a cost's search may take a unit from.
pub(super) fn multi_nodes(sup: &Supply) -> usize {
    if gx_state::mutant::on("coupled-cost-skips-multi") {
        return 0;
    }
    usize::from(sup.multi.len).min(multi::MULTI)
}

/// Takes the source of bucket `b` of `out.multi` out of it when one of its
/// alternatives holds a unit that pays a pip of group `g` and that `pay`
/// admits (CR 605.3a: the source's one `{T}` makes that alternative, and the
/// cost is paid with one of its units; CR 106.6: a unit restricted to a use
/// the paid-for ability does not meet is not one that pays, so a land with a
/// restricted second ability still pays with its plain one). The other units
/// of an alternative of one fixed key stay in the pool, so they go to the
/// cells: of the alternatives that pay, the one that leaves the most (#6402).
/// The units of a colour choice are still lost. None when no alternative pays;
/// else whether units went to the cells.
fn take_multi(out: &mut Supply, b: usize, (g, pay): (usize, u128)) -> Option<bool> {
    let n = usize::from(out.multi.n_alts.get(b).copied().unwrap_or(0)).min(multi::ALTS);
    let (Some(&keys), Some(&amts), Some(&masks)) = (
        out.multi.alt_key.get(b),
        out.multi.alt_amt.get(b),
        out.multi.alt_mask.get(b),
    ) else {
        return None;
    };
    let paying = |(&k, &a, &m): (&u16, &u8, &u8)| {
        let types = if m & TYPE_BITS != 0 {
            m & TYPE_BITS
        } else {
            type_mask(k)
        };
        (a == 1 || a > 1 && !gx_state::mutant::on("coupled-cost-one-unit-alts"))
            && pays_cost(k, pay)
            && m & !(TYPE_BITS | multi::GEN_ONLY) == 0
            && if m & multi::GEN_ONLY != 0 {
                g == super::super::G_GENERIC
            } else {
                accepts(g, k, types)
            }
    };
    let (mut pays, mut rest) = (false, 0u32);
    for (k, a, m) in (keys.iter().zip(&amts).zip(&masks).take(n)).map(|((k, a), m)| (k, a, m)) {
        if !paying((k, a, m)) {
            continue;
        }
        pays = true;
        let left = if *m == 0 { a.saturating_sub(1) } else { 0 };
        if u16::from(left) > mana::count(rest)
            && !gx_state::mutant::on("coupled-cost-alt-rest-lost")
        {
            rest = mana::word(*k, left);
        }
    }
    let taken = pays
        && match (keys.get(..n), amts.get(..n), masks.get(..n)) {
            (Some(k), Some(a), Some(m)) => out.multi.remove_one(k, a, m),
            _ => false,
        };
    if taken && rest != 0 {
        super::super::merge(&mut out.cells, rest);
    }
    taken.then_some(rest != 0)
}
