//! The best paying subset that leaves enough of some candidates untapped
//! (CR 601.2g, 601.2h; #6735).

use super::{Cand, MAX_CANDS, best_admit};
use gx_prog::spell::Pips;
use gx_state::event::mana as unit;
use gx_state::mutant::limit::{self, Limit};

/// Most sets of left-out candidates [`best`] searches before it gives up.
const TRIES: usize = 64;

/// [`best_admit`] among the subsets that take at most `spare` of the candidates
/// in `wanted` (a bitmask over `cands`) and none in `less`, by the same three keys. `None` when none
/// pays, or past [`TRIES`] searches. `cands` is in ascending `key` order.
///
/// The best subset with nothing more left out is the answer when it takes few enough.
/// Else every subset that does leaves out one of the wanted candidates this one
/// takes, so each is left out in turn and the search runs again. Of
/// interchangeable ones only the highest key is: a subset with it and without a
/// lower one is worse than the same subset with the two exchanged.
pub(in super::super) fn best(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    admit: u128,
    (wanted, spare, less): (u32, u32, u32),
    out: &mut [bool; MAX_CANDS],
) -> Option<usize> {
    if cands.len() > MAX_CANDS {
        return None;
    }
    let (mut todo, mut len, mut at) = ([less; TRIES], 1usize, 0usize);
    let mut found: Option<(Rank, u32)> = None;
    while at < len {
        let left_out = todo.get(at).copied()?;
        at += 1;
        let Some(set) = without(pool, pips, cands, admit, left_out) else {
            continue;
        };
        let rank = Rank::of(cands, set);
        if found.is_some_and(|(r, _)| r <= rank) {
            continue;
        }
        let taken = set & wanted;
        if taken.count_ones() <= spare {
            found = Some((rank, set));
            continue;
        }
        for i in (0..cands.len()).filter(|i| taken >> i & 1 != 0) {
            let same = |j: usize| match (cands.get(i), cands.get(j)) {
                (Some(a), Some(b)) => a.creature == b.creature && alike(a, b),
                _ => false,
            };
            let higher = (i + 1..cands.len()).any(|j| taken >> j & 1 != 0 && same(j));
            let next = left_out | 1 << i;
            if higher || todo.iter().take(len).any(|&t| t == next) {
                continue;
            }
            if limit::over(Limit::Tries, len == TRIES) {
                return None;
            }
            *todo.get_mut(len)? = next;
            len += 1;
        }
    }
    let (_, set) = found?;
    for (i, o) in out.iter_mut().enumerate() {
        *o = set >> i & 1 != 0;
    }
    Some(set.count_ones() as usize)
}

/// Whether `a` and `b` add the same mana, whichever ability does it.
fn alike(a: &Cand, b: &Cand) -> bool {
    use super::Yield::{Fixed, Flex};
    match (a.yield_, b.yield_) {
        (Fixed { words: x, .. }, Fixed { words: y, .. }) => x == y,
        (
            Flex {
                rest: r, mask: m, ..
            },
            Flex {
                rest: s, mask: n, ..
            },
        ) => (r, m) == (s, n),
        _ => false,
    }
}

/// The best paying subset of `cands` less `left_out`, as a mask over `cands`.
fn without(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    admit: u128,
    left_out: u32,
) -> Option<u32> {
    let (mut kept, mut at, mut n) = ([Cand::EMPTY; MAX_CANDS], [0usize; MAX_CANDS], 0usize);
    for (i, c) in cands.iter().enumerate() {
        if left_out >> i & 1 == 0
            && let (Some(k), Some(a)) = (kept.get_mut(n), at.get_mut(n))
        {
            (*k, *a, n) = (*c, i, n + 1);
        }
    }
    let mut chosen = [false; MAX_CANDS];
    best_admit(pool, pips, kept.get(..n)?, admit, &mut chosen)?;
    let picked = chosen.iter().zip(at).filter(|(c, _)| **c);
    Some(picked.fold(0, |m, (_, i)| m | 1 << i))
}

/// The rule's three keys: creatures, sources, then the ascending keys.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank(u32, u32, core::cmp::Reverse<u32>);

impl Rank {
    fn of(cands: &[Cand], set: u32) -> Self {
        let of = |(i, c): (usize, &Cand)| u32::from(set >> i & 1 != 0 && c.creature);
        // Of two sets as large, the lower ascending list holds the lowest
        // candidate they differ in: the higher number with the bits reversed.
        let list = core::cmp::Reverse(set.reverse_bits());
        Self(
            cands.iter().enumerate().map(of).sum(),
            set.count_ones(),
            list,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mana::{Supply, pays};

    /// The best set by trying every one: it pays and takes at most `spare` of
    /// `wanted` and none of `less`, and no such set has a lower rank.
    fn brute(pips: &Pips, cands: &[Cand], (wanted, spare, less): (u32, u32, u32)) -> Option<u32> {
        let of = |set: u32| {
            let mut s = Supply::of([0; unit::CELLS]);
            for (_, c) in cands.iter().enumerate().filter(|(i, _)| set >> i & 1 != 0) {
                super::super::add_cand(&mut s, c);
            }
            pays(&s, pips, 0)
        };
        (0..1u32 << cands.len())
            .filter(|&s| s & less == 0 && (s & wanted).count_ones() <= spare && of(s))
            .min_by_key(|&s| Rank::of(cands, s))
    }

    /// CR 601.2g, 601.2h: over drawn boards of up to eight sources, the plan is
    /// the best of every subset that spares the leg, and there is one exactly when
    /// some subset does.
    #[test]
    fn the_plan_is_the_best_of_every_subset_that_spares_the_leg() {
        let mut s = 7u32;
        let mut next = |n: u32| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 16) % n
        };
        let (mut paid, mut moved) = (0, 0);
        for _ in 0..4000 {
            let n = 2 + next(7) as usize;
            let mut cands = [Cand::EMPTY; 8];
            for (i, c) in cands.iter_mut().enumerate() {
                let (creature, ty) = (next(3) == 0, 3 + next(3) as u8);
                let key = unit::key(0, ty, unit::GENERIC);
                *c = match next(4) {
                    0 => Cand::flex(
                        i as u32,
                        creature,
                        unit::key(0, 0, unit::GENERIC),
                        0b1_1000,
                        [0; 6],
                    ),
                    k => Cand::fixed(i as u32, creature, &[unit::word(key, (k / 3 + 1) as u8)], 0)
                        .expect("one word"),
                };
            }
            let cands = &cands[..n];
            let pips = [0, 0, 0, next(2) as u8, next(2) as u8, 0, 0, next(4) as u8];
            let leg = (next(1 << n), next(3), next(1 << n) & next(1 << n));
            let mut out = [false; MAX_CANDS];
            let got = best(&[0; unit::CELLS], &pips, cands, 0, leg, &mut out);
            let set = (0..n).filter(|&i| out[i]).fold(0, |m, i| m | 1u32 << i);
            let want = brute(&pips, cands, leg);
            assert_eq!(got.map(|_| set), want, "{pips:?} {leg:?} {cands:?}");
            paid += u32::from(want.is_some_and(|s| s != 0));
            moved += u32::from(want != brute(&pips, cands, (0, 0, 0)));
        }
        assert!(paid > 1000 && moved > 200, "{paid} paid, {moved} moved");
    }

    /// Ten different wanted sources come first, none may be taken, and four others pay: the
    /// search stops at [`TRIES`] sets with no plan, and counts it (#6653). With four wanted
    /// sources it finds the plan and counts nothing.
    #[test]
    fn a_search_past_its_tries_is_counted() {
        let board = |wanted: u32| {
            let mut cands = [Cand::EMPTY; 14];
            for (i, c) in (0u32..).zip(cands.iter_mut()) {
                // Different sources: each offers its own pair of types.
                let mask = if i < 10 {
                    0b11 << (i % 5) | 1 << (i / 5)
                } else {
                    1 << 5
                };
                *c = Cand::flex(i, i % 2 == 0, unit::key(0, 0, unit::GENERIC), mask, [0; 6]);
            }
            let (first, cands) = (10 - wanted, &cands[..]);
            let leg = ((1u32 << 10) - (1 << first), 0, (1u32 << first) - 1);
            let pips = [0, 0, 0, 0, 0, 0, 0, 4];
            assert!(brute(&pips, cands, leg).is_some(), "a plan exists");
            limit::take();
            let got = best(
                &[0; unit::CELLS],
                &pips,
                cands,
                0,
                leg,
                &mut [false; MAX_CANDS],
            );
            (got, limit::take()[Limit::Tries as usize])
        };
        assert_eq!(board(10), (None, 1));
        assert_eq!(board(4), (Some(4), 0));
    }
}
