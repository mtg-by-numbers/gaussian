//! The bound of [`More`] against a brute-force search of small boards: it never says a seat
//! cannot pay what some split of its permanents pays (CR 118.3, 601.2g, 605.3a).

use super::*;
use crate::mana::merge;

const W: usize = 0;
const R: usize = 3;
const G: usize = 4;
const COLOURS: u8 = 1 << W | 1 << R | 1 << G;

/// A permanent of a small board. Each is a creature, so every cost can tap it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// No mana ability.
    Plain,
    /// `{T}`: one mana of the type.
    Makes(usize),
    /// Taps `n` creatures, and itself when `t` (it is none of the `n` then), for one mana of
    /// a type of `mask`.
    Taps { n: u32, t: bool, mask: u8 },
    /// `{T}`: one red; or `{T}` and the tap of another: one of any of the colours.
    Both,
}
use Kind::{Both, Makes, Plain, Taps};

const fn key(ty: u8) -> u16 {
    unit::key(0, ty, unit::GENERIC)
}

/// The uses [`More::of`] reads off `b`.
fn more(b: &[Kind]) -> More {
    let none = Use {
        cands: [0; SLOT_WORDS],
        n: 1,
        units: 0,
        made: (PLAIN, 0),
        own: None,
    };
    let mut m = More {
        uses: [none; COSTS],
        n: 0,
        of: [0; SLOT_WORDS],
        unread: false,
        mixed: false,
        rough: false,
        out: [0; SLOT_WORDS],
        walks: Cell::new(64),
    };
    for (i, &k) in b.iter().enumerate() {
        let (n, t, mask) = match k {
            Taps { n, t, mask } => (n, t, mask),
            Both => (1, true, COLOURS),
            _ => continue,
        };
        let mut cands = [0u32; SLOT_WORDS];
        cands[0] = ((1 << b.len()) - 1) & !(u32::from(t) << i);
        m.of[0] |= 1 << i;
        let own = t.then_some(i as u16);
        m.add(cands, n, (1, (key(unit::NO_TYPE), mask)), own);
        if k == Both {
            m.add([0; SLOT_WORDS], 0, (1, (key(unit::NO_TYPE), 1 << R)), own);
        }
    }
    m
}

/// The permanents of `b` with a mana ability, as `act_sets::has_mana` says.
fn makes(b: &[Kind]) -> [u32; SLOT_WORDS] {
    let mut out = [0; SLOT_WORDS];
    for (i, k) in b.iter().enumerate() {
        out[0] |= u32::from(*k != Plain) << i;
    }
    out
}

/// What the bound says of `b` and `total`.
fn bound(b: &[Kind], total: &WidePips) -> bool {
    says(b, total, true)
}

/// The same, `exact` or with each use counted by itself.
fn says(b: &[Kind], total: &WidePips, exact: bool) -> bool {
    let supply = &mut |gone: &[u16]| {
        let mut s = Supply::of([0; unit::CELLS]);
        for (i, k) in b.iter().enumerate() {
            if let (Makes(ty), false) = (k, gone.contains(&(i as u16))) {
                merge(&mut s.cells, unit::word(key(*ty as u8), 1));
            }
        }
        Ok::<_, ()>(s)
    };
    let pays = |s: &Supply| u64::from(mana::pays(s, total, 0));
    more(b).bound((&[0; SLOT_WORDS], &makes(b)), (1, exact), &pays, supply) == Ok(1)
}

/// The most permanents of a board, and the counts `0..=MAX` of each of three colours.
const MAX: usize = 9;
const COUNTS: usize = (MAX + 1) * (MAX + 1) * (MAX + 1);

/// The states a search has seen, `(untapped permanents, mana made)`, and the mana of them.
struct Seen {
    states: [u32; (COUNTS << MAX) / 32],
    made: [bool; COUNTS],
}

const fn at([w, r, g]: [u8; 3]) -> usize {
    (w as usize * (MAX + 1) + r as usize) * (MAX + 1) + g as usize
}

/// Every `[W, R, G]` count some order of activations makes from `b` with `up` untapped and
/// `made` made: every split of who taps for mana and who is tapped for a cost. Independent
/// of the code under test.
fn search(b: &[Kind], up: u32, made: [u8; 3], seen: &mut Seen) {
    let state = at(made) << MAX | up as usize;
    if seen.states[state / 32] >> (state % 32) & 1 != 0 {
        return;
    }
    seen.states[state / 32] |= 1 << (state % 32);
    seen.made[at(made)] = true;
    let mut go = |up: u32, mask: u8| {
        for (j, ty) in [W, R, G].into_iter().enumerate() {
            if mask >> ty & 1 != 0 {
                let mut m = made;
                m[j] += 1;
                search(b, up, m, seen);
            }
        }
    };
    for (i, &k) in b.iter().enumerate() {
        let on = up >> i & 1 != 0;
        let (n, t, mask) = match k {
            Plain => continue,
            Makes(ty) => (0, true, 1 << ty),
            Taps { n, t, mask } => (n, t, mask),
            Both => {
                if on {
                    go(up & !(1 << i), 1 << R);
                }
                (1, true, COLOURS)
            }
        };
        if t && !on {
            continue;
        }
        let rest = if t { up & !(1 << i) } else { up };
        for set in 0..1u32 << b.len() {
            if set & !rest == 0 && set.count_ones() == n {
                go(rest & !set, mask);
            }
        }
    }
}

/// The mana `b` can make, by [`at`].
fn brute(b: &[Kind]) -> [bool; COUNTS] {
    let mut seen = Seen {
        states: [0; (COUNTS << MAX) / 32],
        made: [false; COUNTS],
    };
    search(b, (1 << b.len()) - 1, [0; 3], &mut seen);
    seen.made
}

/// The counts `made` holds.
fn counts(made: &[bool; COUNTS]) -> impl Iterator<Item = [u8; 3]> + '_ {
    let of = |i: usize| {
        [
            i / (MAX + 1) / (MAX + 1),
            i / (MAX + 1) % (MAX + 1),
            i % (MAX + 1),
        ]
    };
    (0..COUNTS)
        .filter(|&i| made[i])
        .map(move |i| of(i).map(|n| n as u8))
}

fn total(c: [u8; 3], generic: u8) -> WidePips {
    let mut typed = [0u8; 7];
    (typed[W], typed[R], typed[G]) = (c[0], c[1], c[2]);
    WidePips {
        typed,
        generic: u16::from(generic),
    }
}

/// Compares every board of `n` permanents out of `kinds`, in any mix; how many there are.
/// Fails on a cost the search pays and the bound does not.
fn compare(kinds: &[Kind], n: usize) -> usize {
    let (mut pick, mut boards) = ([0usize; MAX], 0);
    loop {
        let mut b = [Plain; MAX];
        for (b, &k) in b.iter_mut().zip(&pick[..n]) {
            *b = kinds[k];
        }
        check(&b[..n]);
        boards += 1;
        // The next multiset: raise the last pick that can go up, and those after it to it.
        let Some(i) = (0..n).rev().find(|&i| pick[i] + 1 < kinds.len()) else {
            return boards;
        };
        let k = pick[i] + 1;
        pick[i..n].fill(k);
    }
}

/// [`compare`] for one board and each cost of up to two of each colour and two generic.
fn check(b: &[Kind]) {
    let made = brute(b);
    let units = |m: &[u8; 3]| m.iter().sum::<u8>();
    for i in 0..81u8 {
        let (c, generic) = ([i / 27, i / 9 % 3, i / 3 % 3], i % 3);
        let paid = counts(&made)
            .any(|m| m.iter().zip(&c).all(|(m, c)| m >= c) && units(&m) >= units(&c) + generic);
        let may = bound(b, &total(c, generic));
        assert!(!may || says(b, &total(c, generic), false), "{b:?} {c:?}");
        assert!(may || !paid, "{b:?} pays {c:?} and {generic} generic");
    }
}

const ONE: Kind = Taps {
    n: 1,
    t: false,
    mask: 1 << G,
};
const TWO: Kind = Taps {
    n: 2,
    t: false,
    mask: COLOURS,
};
const T_ONE: Kind = Taps {
    n: 1,
    t: true,
    mask: COLOURS,
};
const T_TWO: Kind = Taps {
    n: 2,
    t: true,
    mask: COLOURS,
};

#[test]
fn the_bound_is_never_below_a_brute_force_count() {
    let kinds = [Plain, Makes(G), Makes(R), ONE, TWO, T_ONE, T_TWO, Both];
    let n: usize = (1..=5).map(|n| compare(&kinds, n)).sum();
    assert_eq!(n, 1286);
}

#[test]
fn the_bound_is_never_below_a_brute_force_count_of_six() {
    assert_eq!(compare(&[Plain, Makes(G), TWO, T_ONE, ONE], 6), 210);
}

/// `k` creatures that make green and one source that taps another for any colour: its white
/// costs one green. Up to [`HELPERS`] of them that is told; past it each counts twice.
#[test]
fn past_the_helpers_a_creature_counts_twice() {
    for k in [HELPERS - 1, HELPERS, HELPERS + 1] {
        let mut b = [Makes(G); MAX];
        b[k] = T_ONE;
        let (b, k8) = (&b[..=k], k as u8);
        let made = brute(b);
        let most = counts(&made).filter(|m| m[0] == 1).map(|m| m[2]).max();
        assert_eq!(most, Some(k8 - 1));
        assert!(bound(b, &total([1, 0, k8 - 1], 0)), "{k} is paid");
        assert_eq!(bound(b, &total([1, 0, k8], 0)), k > HELPERS, "{k}");
    }
}

/// Three sources with `{T}` and a cost of one tap beside `k` plain creatures give `8 (k + 5)`
/// choices of uses (the fourth cost, with no `{T}`, can also tap the sources and itself).
/// Up to [`WAYS`] of them one permanent pays one cost; past it each use counts by itself.
#[test]
fn past_the_ways_every_use_counts_by_itself() {
    for k in 3..=5usize {
        let mut b = [Plain; MAX];
        b[..3].fill(T_ONE);
        b[3] = ONE;
        let b = &b[..4 + k];
        let made = brute(b);
        let most = counts(&made).map(|m| m.iter().sum::<u8>()).max().unwrap();
        assert!(bound(b, &total([0; 3], most)), "{k} is paid");
        let all = k as u8 + 4 + 3;
        assert!(most < all);
        assert_eq!(
            bound(b, &total([0; 3], all)),
            8 * (k as u32 + 5) > WAYS,
            "{k}"
        );
    }
}
