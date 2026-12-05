//! `gx-compile::filter::clause`: the disjunctive form's conjunctions, merged
//! and reduced (02 "Filter compile"): subsumption, simplification, the
//! controller and owner patch merge and one conjunction's clause.

use super::{Conj, Lit, Refusal};
use gx_prog::filter::{Clause, atom, cmp, patch, sig};

/// Whether conjunction `a` subsumes `b` (every object matching `b` matches `a`).
fn subsumes(a: &Conj, b: &Conj) -> bool {
    let (ca, aa) = a;
    let (cb, ab) = b;
    (ca.patch == patch::NONE || ca.patch == cb.patch)
        && (ca.mask & !cb.mask) == 0
        && (cb.want & ca.mask) == ca.want
        && aa.iter().all(|x| ab.contains(x))
}

/// Simplifies DNF conjunctions by deduplicating atoms, merging 1-bit
/// complementary clauses and dropping subsumed clauses.
pub(super) fn simplify(mut list: Vec<Conj>) -> Vec<Conj> {
    for (_, a) in &mut list {
        a.sort_unstable();
        a.dedup();
    }
    loop {
        let mut merged = false;
        'outer: for i in 0..list.len() {
            for j in i + 1..list.len() {
                if list[i].0.patch == list[j].0.patch
                    && list[i].0.mask == list[j].0.mask
                    && list[i].1 == list[j].1
                {
                    let diff = list[i].0.want ^ list[j].0.want;
                    if diff.count_ones() == 1 {
                        list[i].0.mask &= !diff;
                        list[i].0.want &= !diff;
                        list.remove(j);
                        merged = true;
                        break 'outer;
                    }
                }
            }
        }
        if !merged {
            break;
        }
    }
    let mut keep: Vec<Conj> = Vec::with_capacity(list.len());
    for c in list {
        if keep.iter().any(|k| subsumes(k, &c)) {
            continue;
        }
        keep.retain(|k| !subsumes(&c, k));
        keep.push(c);
    }
    keep
}

/// The patch holding both `p` and `q`, `None` when a controller (or an owner)
/// half of one contradicts the other's.
fn merge_patch(p: u8, q: u8) -> Option<u8> {
    let half = |has: fn(u8) -> bool, ne: fn(u8) -> bool| match (has(p), has(q)) {
        (true, true) if ne(p) != ne(q) => Err(()),
        (true, _) => Ok(Some(ne(p))),
        (_, true) => Ok(Some(ne(q))),
        _ => Ok(None),
    };
    let c = half(patch::has_ctrl, patch::ctrl_ne).ok()?;
    let o = half(patch::has_owner, patch::owner_ne).ok()?;
    Some(match (c, o) {
        (Some(false), None) => patch::CTRL_EQ,
        (Some(true), None) => patch::CTRL_NE,
        (None, Some(false)) => patch::OWNER_EQ,
        (None, Some(true)) => patch::OWNER_NE,
        (Some(c), Some(o)) => patch::CTRL_EQ_OWNER_EQ + 2 * u8::from(c) + u8::from(o),
        (None, None) => patch::NONE,
    })
}

/// One conjunction as a clause and its atoms, None when contradictory.
pub(super) fn clause(lits: &[Lit]) -> Result<Option<Conj>, Refusal> {
    let (mut mask, mut want, mut p) = (0u128, 0u128, patch::NONE);
    let mut atoms = Vec::new();
    for l in lits {
        match *l {
            Lit::Sig(m, w) => {
                if mask & m & (want ^ w) != 0 {
                    return Ok(None);
                }
                mask |= m;
                want |= w;
            }
            Lit::Patch(q) if p == patch::NONE || p == q => p = q,
            // CR 108.3, 109.4: a controller and an owner relation combine; two
            // of one kind that differ contradict.
            Lit::Patch(q) => match merge_patch(p, q) {
                Some(both) => p = both,
                None => return Ok(None),
            },
            Lit::Atom(k, c, v) => atoms.push((k, c, v)),
            Lit::True => {}
        }
    }
    // A one-hot field holds one bit: two wanted zones contradict.
    if (want >> sig::ZONE & 0xff).count_ones() > 1 {
        return Ok(None);
    }
    // A TYPE_ANY atom contradicts when the clause forces every bit in its mask to 0.
    let (tmask, twant) = ((mask >> sig::TYPES) as u16, (want >> sig::TYPES) as u16);
    for &(k, c, v) in &atoms {
        if k == atom::TYPE_ANY && c == cmp::EQ {
            let m = v as u16;
            if m == 0 || (tmask & m == m && twant & m == 0) {
                return Ok(None);
            }
        }
    }
    Ok(Some((
        Clause {
            mask,
            want,
            patch: p,
        },
        atoms,
    )))
}
