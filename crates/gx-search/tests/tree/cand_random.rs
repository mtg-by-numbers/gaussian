//! (x) `Config::cand_random`: a root with more moves than `candidates` keeps
//! one drawn at random from the moves the cut leaves out in its last slot.
//!
//! The draw is the decision's, not a world's: held worlds of 0, 1, 3 and 5
//! search the same candidates. The base answer and the other kept candidates
//! are untouched, a root that fits in the limit is left alone, and with the key
//! off the whole [`Outcome`](gx_search::tree::Outcome) is today's, bit for bit
//! (the play hashes of the other tree tests hold it as well).

use gx_search::sim::Config;
use gx_search::tree::Searcher;

use super::{SEED, outcome, roots};

/// A small limit, so most roots have moves to cut.
const LIMIT: u8 = 3;

fn cfg(random: bool, worlds: u32) -> Config {
    Config {
        sims: 12,
        candidates: LIMIT,
        worlds,
        cand_random: random,
        ..Config::DEFAULT
    }
}

#[test]
fn the_last_slot_is_one_draw_per_decision() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut s = Searcher::new(fx.program());
    let (mut drawn, mut fits) = (0u32, 0u32);
    let mut picks = std::collections::BTreeSet::new();
    for r in fx.all() {
        let off = outcome(&mut s, r, fx.program(), SEED, &cfg(false, 0));
        assert_eq!(off.root_random, None, "{}: off marks nothing", r.label);
        let on = outcome(&mut s, r, fx.program(), SEED, &cfg(true, 0));
        let Some(i) = on.root_random else {
            // Nothing drawn: the outcome is the off outcome, bit for bit.
            assert_eq!(on, off, "{}: nothing to draw, nothing changes", r.label);
            fits += u32::from(off.root_n < LIMIT);
            continue;
        };
        drawn += 1;
        let (i, n) = (usize::from(i), usize::from(on.root_n));
        assert_eq!(n, usize::from(LIMIT), "{}: the cap was reached", r.label);
        assert_eq!(i, n - 1, "{}: the last slot", r.label);
        assert_eq!(on.root_keys[..i], off.root_keys[..i], "{}: kept", r.label);
        assert_eq!(on.root_codes[..i], off.root_codes[..i], "{}", r.label);
        assert_eq!(on.base, off.base, "{}: the base answer stays", r.label);
        assert!(
            !off.root_keys[..n].contains(&on.root_keys[i]),
            "{}: the draw is a move the cut left out",
            r.label
        );
        assert!(
            usize::from(on.root_codes[i]) < r.codes.len(),
            "{}: its code indexes the legal list",
            r.label
        );
        picks.insert((on.root_keys[i], on.root_codes[i]));
        // One draw a decision: each held-world count searches the same slot.
        for worlds in [1, 3, 5] {
            let w = outcome(&mut s, r, fx.program(), SEED, &cfg(true, worlds));
            assert_eq!(w.root_random, on.root_random, "{}: {worlds} worlds", r.label);
            assert_eq!(w.root_keys[..n], on.root_keys[..n], "{}: {worlds}", r.label);
            assert_eq!(w.root_codes[..n], on.root_codes[..n], "{}: {worlds}", r.label);
        }
    }
    assert!(drawn > 0, "no root had moves to cut: the test proves nothing");
    eprintln!("cand_random: {drawn} roots drew, {fits} fit in the limit, {} distinct", picks.len());
}

/// The seed is the decision's: another decision seed draws again, and over
/// the roots that have moves to cut the draws are not all one move.
#[test]
fn the_draw_follows_the_decision_seed() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut s = Searcher::new(fx.program());
    let mut varied = false;
    for r in fx.all() {
        let a = outcome(&mut s, r, fx.program(), SEED, &cfg(true, 0));
        let again = outcome(&mut s, r, fx.program(), SEED, &cfg(true, 0));
        assert_eq!(a, again, "{}: the same seed, the same search", r.label);
        if a.root_random.is_none() {
            continue;
        }
        let i = usize::from(a.root_n) - 1;
        for seed in 1..=24u64 {
            let b = outcome(&mut s, r, fx.program(), SEED ^ seed, &cfg(true, 0));
            varied |= b.root_keys[i] != a.root_keys[i];
        }
    }
    assert!(varied, "no seed changed a draw");
}
