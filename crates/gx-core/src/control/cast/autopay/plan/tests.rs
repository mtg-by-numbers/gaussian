//! Planner unit tests that read the search itself (CR 601.2g, 601.2h, 118.3;
//! D-XPAR1 grain rule 2): large costs over many interchangeable sources, and
//! the class walk against the full walk.

use gx_state::event::mana as unit;

use super::search::{Acc, Search};
use super::{Cand, MAX_NODES, best};

const RED: u8 = 3;
const GREEN: u8 = 4;
const COLORLESS: u8 = 5;

const fn word(ty: u8, n: u8) -> u32 {
    unit::word(unit::key(0, ty, unit::GENERIC), n)
}

/// One window: the cost, its sources as `(key, creature, type, units)`.
struct Window {
    pips: [u8; 8],
    srcs: &'static [(u32, bool, u8, u8)],
}

impl Window {
    fn cands(&self) -> ([Cand; 24], usize) {
        let mut c = [Cand::EMPTY; 24];
        for (dst, &(key, creature, ty, n)) in c.iter_mut().zip(self.srcs) {
            *dst = Cand::fixed(key, creature, &[word(ty, n)], 0).expect("one word");
        }
        (c, self.srcs.len())
    }
}

const fn b(key: u32) -> (u32, bool, u8, u8) {
    (key, false, 2, 1)
}
const fn g(key: u32) -> (u32, bool, u8, u8) {
    (key, false, GREEN, 1)
}
const fn c(key: u32, n: u8) -> (u32, bool, u8, u8) {
    (key, false, COLORLESS, n)
}

/// The five windows the 1205a cross-engine run planned with the fallback
/// (commander casts with a large tax, CR 903.8): basics of one colour, a
/// rock adding two colourless late in key order, and one-colourless rocks.
const REPRO: [Window; 5] = [
    Window {
        pips: [0, 0, 1, 0, 0, 0, 0, 12],
        srcs: &[
            b(402),
            b(403),
            b(404),
            b(405),
            b(407),
            b(408),
            b(411),
            b(415),
            c(416, 1),
            b(423),
            b(425),
            c(426, 1),
            b(428),
            b(429),
            c(434, 2),
            b(438),
        ],
    },
    Window {
        pips: [0, 0, 1, 0, 0, 0, 0, 14],
        srcs: &[
            b(402),
            b(403),
            b(404),
            b(405),
            b(407),
            b(408),
            b(411),
            b(415),
            c(416, 1),
            b(423),
            b(425),
            c(426, 1),
            b(428),
            b(429),
            c(434, 2),
            b(438),
            b(443),
            b(445),
        ],
    },
    Window {
        pips: [0, 0, 0, 0, 2, 0, 0, 8],
        srcs: &[
            g(402),
            c(404, 1),
            g(405),
            g(406),
            g(410),
            g(412),
            g(414),
            g(417),
            g(424),
            g(425),
            g(427),
            g(429),
            c(430, 2),
            g(431),
        ],
    },
    Window {
        pips: [0, 0, 0, 0, 2, 0, 0, 10],
        srcs: &[
            g(402),
            c(404, 1),
            g(405),
            g(406),
            g(410),
            g(412),
            g(414),
            g(417),
            g(424),
            g(425),
            g(427),
            g(429),
            c(430, 2),
            g(431),
            g(435),
        ],
    },
    Window {
        pips: [0, 0, 0, 0, 2, 0, 0, 6],
        srcs: &[
            g(402),
            c(404, 1),
            g(405),
            g(406),
            g(410),
            g(412),
            g(414),
            g(417),
            g(424),
            g(425),
            g(427),
            g(429),
            c(430, 2),
            g(431),
            g(435),
            (437, true, GREEN, 1),
            g(438),
            g(439),
            g(440),
            (441, true, GREEN, 3),
        ],
    },
];

/// The chosen keys of `out`, ascending.
fn chosen_keys(cands: &[Cand], out: &[bool]) -> ([u32; 24], usize) {
    let mut keys = [0u32; 24];
    let mut k = 0usize;
    for (cand, _) in cands.iter().zip(out).filter(|(_, b)| **b) {
        keys[k] = cand.key;
        k += 1;
    }
    keys[..k].sort_unstable();
    (keys, k)
}

/// CR 601.2g-h, 118.3: every repro window finds its set: the two-colourless
/// rock plus the lowest-keyed other sources, inside the node budget.
#[test]
fn large_costs_over_interchangeable_sources_find_their_sets() {
    let pool = [0u32; unit::CELLS];
    let want: [&[u32]; 5] = [
        &[402, 403, 404, 405, 407, 408, 411, 415, 416, 423, 425, 434],
        &[
            402, 403, 404, 405, 407, 408, 411, 415, 416, 423, 425, 426, 428, 434,
        ],
        &[402, 404, 405, 406, 410, 412, 414, 417, 430],
        &[402, 404, 405, 406, 410, 412, 414, 417, 424, 425, 430],
        &[402, 404, 405, 406, 410, 412, 430],
    ];
    for (w, want) in REPRO.iter().zip(want) {
        let (cands, n) = w.cands();
        let cands = &cands[..n];
        let mut search = Search::new(&pool, &w.pips, cands, 0);
        let found = search.run(Acc::of_pool(&pool, 0));
        // 73 to 177 nodes measured; the full walk spends all 4096.
        assert!(
            search.nodes() < MAX_NODES / 8,
            "pips={:?} n={n} nodes={}",
            w.pips,
            search.nodes()
        );
        assert!(
            found.is_some(),
            "pips={:?} nodes={}",
            w.pips,
            search.nodes()
        );
        let mut out = [false; 24];
        assert_eq!(best(&pool, &w.pips, cands, &mut out), Some(want.len()));
        let (keys, k) = chosen_keys(cands, &out);
        assert_eq!(&keys[..k], want, "pips={:?}", w.pips);
    }
}

/// A small deterministic generator (xorshift32).
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

/// A source drawn from a small palette, so interchangeable sources are common.
fn random_cand(r: &mut Rng, key: u32) -> Cand {
    let creature = r.below(4) == 0;
    let rest = unit::key(0, 0, unit::GENERIC) & 0xf0ff;
    let abil = [0, 1, 2, 3, 4, 5];
    match r.below(8) {
        0 | 1 => Cand::one(key, creature, GREEN),
        2 => Cand::one(key, creature, RED),
        3 => Cand::fixed(key, creature, &[word(COLORLESS, 2)], 0).expect("one word"),
        4 => Cand::fixed(key, creature, &[word(RED, 1), word(GREEN, 1)], 1).expect("two words"),
        5 => Cand::flex(key, creature, rest, (1 << RED) | (1 << GREEN), abil),
        6 => Cand::flex(key, creature, rest, (1 << RED) | 1, abil),
        _ => Cand::one(key, creature, COLORLESS),
    }
}

/// The class walk returns exactly the full walk's set on every small board the
/// full walk plans inside its budget, and no set where it proves none.
#[test]
fn class_walk_matches_the_full_walk() {
    let mut r = Rng(0x2b7e_1516);
    let mut planned = 0u32;
    for _ in 0..4000 {
        let n = 1 + r.below(10) as usize;
        let mut cands = [Cand::EMPTY; 10];
        for (i, cand) in cands.iter_mut().enumerate().take(n) {
            // Distinct keys in a scrambled order.
            let key = (i as u32 * 7 + r.below(7) * 100) % 1000 + 1;
            *cand = random_cand(&mut r, key);
        }
        let cands = &cands[..n];
        let mut pips = [0u8; 8];
        pips[usize::from(RED)] = r.below(3) as u8;
        pips[usize::from(GREEN)] = r.below(3) as u8;
        pips[7] = r.below(8) as u8;
        let mut pool = [0u32; unit::CELLS];
        if r.below(3) == 0 {
            pool[0] = word(GREEN, 1);
        }
        let acc = Acc::of_pool(&pool, 0);
        let mut full = Search::new(&pool, &pips, cands, 0);
        let old = full.run_with(acc, false);
        let mut grouped = Search::new(&pool, &pips, cands, 0);
        let new = grouped.run_with(acc, true);
        assert!(
            grouped.nodes() <= full.nodes(),
            "pips={pips:?} cands={cands:?}"
        );
        if old.is_some() || full.nodes() < MAX_NODES {
            assert_eq!(new, old, "pips={pips:?} pool={pool:?} cands={cands:?}");
        }
        planned += u32::from(old.is_some());
    }
    assert!(planned > 1000, "the boards exercise the planner: {planned}");
}
