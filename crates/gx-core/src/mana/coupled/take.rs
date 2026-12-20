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
/// So do a colour choice's ([`multi::ONE_TYPE`], CR 106.1, 106.4), as
/// [`one_type_rest`] keeps them. None when no alternative pays; else whether
/// units went back.
fn take_multi(out: &mut Supply, b: usize, (g, pay): (usize, u128)) -> Option<bool> {
    let n = usize::from(out.multi.n_alts.get(b).copied().unwrap_or(0)).min(multi::ALTS);
    let (Some(&keys), Some(&amts), Some(&masks)) = (
        out.multi.alt_key.get(b),
        out.multi.alt_amt.get(b),
        out.multi.alt_mask.get(b),
    ) else {
        return None;
    };
    let (mut pays, mut rest, mut one) = (false, 0u32, 0u8);
    for ((&k, &a), &m) in keys.iter().zip(&amts).zip(&masks).take(n) {
        if !pays_pip((k, a, m), (g, pay)) {
            continue;
        }
        pays = true;
        let (r, o) = rest_of((k, a, m), g);
        if mana::count(r) > mana::count(rest) && !gx_state::mutant::on("coupled-cost-alt-rest-lost")
        {
            (rest, one) = (r, o);
        }
    }
    let taken = pays
        && match (keys.get(..n), amts.get(..n), masks.get(..n)) {
            (Some(k), Some(a), Some(m)) => out.multi.remove_one(k, a, m),
            _ => false,
        };
    if taken && one != 0 {
        // Past `MULTI` buckets the rest is lost: the search only refuses.
        let left = u8::try_from(mana::count(rest)).unwrap_or(u8::MAX);
        let _ = out.multi.push_with(&[mana::key_of(rest)], &[left], &[one]);
    } else if taken && rest != 0 {
        super::super::merge(&mut out.cells, rest);
    }
    taken.then_some(rest != 0)
}

/// Whether a unit of the multi-unit alternative `(k, a, m)` pays a pip of
/// group `g` as the cost of an ability whose source admits `pay`.
fn pays_pip((k, a, m): (u16, u8, u8), (g, pay): (usize, u128)) -> bool {
    let types = if m & TYPE_BITS != 0 {
        m & TYPE_BITS
    } else {
        type_mask(k)
    };
    (a == 1 || a > 1 && !gx_state::mutant::on("coupled-cost-one-unit-alts"))
        && pays_cost(k, pay)
        && m & !(TYPE_BITS | multi::GEN_ONLY | one_type()) == 0
        && if m & multi::GEN_ONLY != 0 {
            g == super::super::G_GENERIC
        } else {
            accepts(g, k, types)
        }
}

/// The units alternative `(k, a, m)` keeps in the pool once one of them paid
/// a pip of group `g`, and their `ONE_TYPE` mask (0: plain cells): the rest of
/// a fixed key or of a colour choice ([`one_type_rest`]); none of one
/// flexible unit.
fn rest_of((k, a, m): (u16, u8, u8), g: usize) -> (u32, u8) {
    let left = a.saturating_sub(1);
    if m == 0 {
        (mana::word(k, left), 0)
    } else if m & multi::ONE_TYPE != 0 {
        one_type_rest(k, left, m, g)
    } else {
        (0, 0)
    }
}

/// The mask bit of a colour choice ([`multi::ONE_TYPE`]) that may pay a pip
/// (CR 106.1, 605.3a; engine point `coupled-cost-refuses-colour-choice`:
/// wrong, none does).
fn one_type() -> u8 {
    if gx_state::mutant::on("coupled-cost-refuses-colour-choice") {
        0
    } else {
        multi::ONE_TYPE
    }
}

/// The units a colour choice of `left` more units of key `k` and mask `m`
/// keeps once one of them paid a pip of group `g` (CR 106.1: all of them are
/// the one type chosen), and the `ONE_TYPE` mask they keep: the units of that
/// pip's type when it names one, so plain cells (mask 0); else one choice of
/// `left` units still among `m`'s types (engine point
/// `coupled-cost-colour-choice-rest-lost`: wrong, none).
fn one_type_rest(k: u16, left: u8, m: u8, g: usize) -> (u32, u8) {
    if gx_state::mutant::on("coupled-cost-colour-choice-rest-lost") {
        return (0, 0);
    }
    if g < mana::TYPES {
        return (mana::word((k & !0x0f00) | (g as u16) << 8, left), 0);
    }
    (mana::word(k, left), m)
}
