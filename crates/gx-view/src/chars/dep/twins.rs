//! Twin effects in one layer run (CR 613.7, 613.8a, 613.8c): two makings of one
//! effect on one locked object. The provider test reads an entry through its
//! source, scope, routine, part and the record's registers and controller; the
//! timestamp and the effect id only tell two effects apart, and a filter or a
//! value is the record's hash. So until one of them applies, twins give and
//! get the same answers, and one test serves the set. Each twin still applies
//! at its own place: the sets only share the questions.
//!
//! A set holds for a whole run: applying a group changes only the started bit
//! of that group, and the group is then closed. Nothing is kept past the run.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX_GROUPS, refmode};
use crate::ce;
use crate::chars::Walk;
use crate::derive;
use gx_state::event::emit::ce_scope;

/// Whether the entries of `a` and `b` are pairwise twins.
fn twins<'e>(
    w: &Walk<'_, '_>,
    mut a: impl Iterator<Item = &'e Entry>,
    mut b: impl Iterator<Item = &'e Entry>,
) -> bool {
    loop {
        let (x, y) = match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) => (&x.ce, &y.ce),
            _ => return false,
        };
        let same = x.record != ce::NO_RECORD
            && y.record != ce::NO_RECORD
            && x.scope == y.scope
            && x.scope != ce_scope::NONE
            && (x.src, x.routine, x.part, x.layer) == (y.src, y.routine, y.part, y.layer)
            && (x.flags, x.zones, x.text_map, x.reserve)
                == (y.flags, y.zones, y.text_map, y.reserve)
            && derive::has(w.started, x.effect as usize)
                == derive::has(w.started, y.effect as usize)
            && match (w.f.ce.get(x.record as usize), w.f.ce.get(y.record as usize)) {
                (Some(r), Some(q)) => r.regs == q.regs && r.controller() == q.controller(),
                _ => false,
            };
        if !same {
            return false;
        }
    }
}

/// The twin set of each group `0..ng`, itself included, as a bitmask. `run(g)`
/// yields the entries of group `g`. With the debug switch on, a group is its
/// own set.
pub(super) fn of<'e, I: Iterator<Item = &'e Entry>>(
    w: &Walk<'_, '_>,
    ng: usize,
    run: impl Fn(usize) -> I,
) -> [u64; MAX_GROUPS] {
    let mut out = [0u64; MAX_GROUPS];
    for i in 0..ng {
        if out.get(i).is_some_and(|&m| m != 0) {
            continue;
        }
        let mut set = 1u64 << i;
        if !refmode::on() {
            for j in i + 1..ng {
                if out.get(j).is_some_and(|&m| m == 0) && twins(w, run(i), run(j)) {
                    set |= 1 << j;
                }
            }
        }
        for (j, o) in out.iter_mut().enumerate() {
            if set >> j & 1 != 0 {
                *o = set;
            }
        }
    }
    out
}

/// The entries of the group whose entry indexes are the bits of `mask`.
pub(super) fn picked(entries: &[Entry], mask: u32) -> impl Iterator<Item = &Entry> {
    (0..32)
        .filter(move |i| mask >> i & 1 != 0)
        .filter_map(|i| entries.get(i))
}

/// Whether the round fills row `gx` itself: it is the first open member of its
/// set, and the set is not that of `earliest`, whose row is filled already.
pub(super) fn leads(tw: &[u64; MAX_GROUPS], gx: usize, earliest: usize, applied: u64) -> bool {
    let set = tw.get(gx).copied().unwrap_or(1 << gx);
    applied >> gx & 1 == 0
        && (set & !applied).trailing_zeros() as usize == gx
        && set >> earliest & 1 == 0
}

/// The open groups of `0..ng` that group `gx` may wait for, one per twin set:
/// `todo` is walked with [`take`].
pub(super) fn candidates(ng: usize, applied: u64, gx: usize) -> u64 {
    let all = if ng >= MAX_GROUPS {
        u64::MAX
    } else {
        (1 << ng) - 1
    };
    all & !applied & !(1 << gx)
}

/// Takes the first group of `todo` and returns it with its open set (itself
/// included), which leaves `todo`.
pub(super) fn take(tw: &[u64; MAX_GROUPS], todo: &mut u64) -> (usize, u64) {
    let gy = todo.trailing_zeros() as usize;
    let same = tw.get(gy).copied().unwrap_or(1 << gy) & *todo | 1 << gy;
    *todo &= !same;
    (gy, same)
}

/// Writes the row of `gx`, whose open providers are `row`, to every open twin
/// of `gx` through `put(group, row)`. A twin that provides for `gx` stands for
/// all of them, so each waits for the others but not for itself.
pub(super) fn spread(
    tw: &[u64; MAX_GROUPS],
    (gx, applied): (usize, u64),
    row: u64,
    mut put: impl FnMut(usize, u64),
) {
    let mine = tw.get(gx).copied().unwrap_or(1 << gx) & !applied;
    let full = if row & mine != 0 { row | mine } else { row };
    let mut bits = mine;
    while bits != 0 {
        let g = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        put(g, full & !(1 << g));
    }
}
