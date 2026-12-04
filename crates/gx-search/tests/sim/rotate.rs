//! Held worlds never replay a `(candidate, world)` pair.
//!
//! The flat strategy applies candidate `j % n` in world `world_for(j, n,
//! cfg.worlds)`: no held world (`cfg.worlds == 0`) gives one fresh world per
//! simulation, and `K` held worlds rotate one block of `lcm(n, K)`
//! simulations at a time, so every block deals fresh worlds and a duplicate
//! rollout is never counted as new evidence (the same deal and the same chance
//! stream would make it a repeat, and a cached repeat is still a sample with no
//! new information).
//!
//! Three guards: no pair twice within a block and no world twice across
//! blocks; the default `worlds == 0` sequence is `world_index`'s, untouched;
//! and a real root at `worlds: 2, candidates: 3, sims: 12` is deterministic
//! and plays twelve distinct `(candidate, world seed)` pairs.

use gx_search::determinise::world_seed;
use gx_search::sim::flat::{Searcher, world_for};
use gx_search::sim::{Config, world_index};

use super::roots;

/// The block `world_for` rotates on: `lcm(a, b)`, computed here so the test
/// does not take the rule from the code it checks.
fn lcm(a: u32, b: u32) -> u32 {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
    }
    a / x * b
}

/// No `(candidate, world)` pair twice: one block of `lcm(n, worlds)`
/// simulations holds every pair once, and a block's worlds are its own, so the
/// next block deals fresh ones.
#[test]
fn no_pair_twice() {
    const BLOCKS: usize = 4;
    for n in 1..=6u32 {
        for worlds in 1..=4u32 {
            let p = lcm(n, worlds) as usize;
            let mut blocks: Vec<Vec<(u32, u32)>> = (0..BLOCKS).map(|_| Vec::new()).collect();
            for j in 0..(BLOCKS as u32 * p as u32) {
                let b = (j as usize) / p;
                blocks[b].push((j % n, world_for(j, n, worlds)));
            }
            for (b, pairs) in blocks.iter().enumerate() {
                assert_eq!(pairs.len(), p, "n {n} worlds {worlds} block {b}: length");
                for (i, pair) in pairs.iter().enumerate() {
                    assert!(
                        !pairs[..i].contains(pair),
                        "n {n} worlds {worlds} block {b}: {pair:?} repeats at {i}"
                    );
                }
                let first = b as u32 * worlds;
                for &(_, w) in pairs {
                    assert!(
                        (first..first + worlds).contains(&w),
                        "n {n} worlds {worlds} block {b}: world {w} is not this block's"
                    );
                }
                assert_eq!(
                    (first..first + worlds)
                        .filter(|&w| pairs.iter().any(|&(_, x)| x == w))
                        .count(),
                    worlds as usize,
                    "n {n} worlds {worlds} block {b}: it does not deal every world"
                );
            }
        }
    }
}

/// The default is untouched: `worlds == 0` is one fresh world per simulation,
/// which is `world_index`'s rule, and a `Config::DEFAULT` run of a real root is
/// the same `Outcome` twice (the flat tests in `tests/sim.rs` pin the rest).
#[test]
fn default_unchanged() {
    for n in 1..=6u32 {
        for j in 0..1000u32 {
            assert_eq!(world_for(j, n, 0), j, "n {n} j {j}: worlds 0 is world j");
            assert_eq!(
                world_for(j, n, 0),
                world_index(j, 0),
                "n {n} j {j}: the rule the loop is keeping"
            );
        }
    }
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.roots.iter().enumerate() {
        let one = super::outcome(&mut s, r, fx.program(), super::SEED, &cfg);
        let two = super::outcome(&mut s, r, fx.program(), super::SEED, &cfg);
        assert_eq!(one, two, "root {i}: the default run moved");
        assert!(one.sims > 0, "root {i}: no simulations");
    }
}

/// Held worlds play fresh deals: the run is deterministic, and its twelve
/// `(candidate, world seed)` pairs are twelve distinct pairs — the old
/// `j % worlds` rule gives six, each counted twice as new evidence.
#[test]
fn held_worlds_play_fresh_deals() {
    let Some(fx) = roots::build() else {
        return;
    };
    let found = fx
        .roots
        .iter()
        .enumerate()
        .find(|(_, r)| r.codes.len() >= 3);
    let Some((i, r)) = found else {
        panic!("no root poses three codes");
    };
    let cfg = Config {
        sims: 12,
        worlds: 2,
        candidates: 3,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let one = super::outcome(&mut s, r, fx.program(), super::SEED, &cfg);
    let two = super::outcome(&mut s, r, fx.program(), super::SEED, &cfg);
    assert_eq!(one, two, "root {i}: the held-worlds run moved");
    assert_eq!(one.sims, cfg.sims, "root {i}: not the whole budget");
    assert_eq!(one.failures(), 0, "root {i}: {one:?}");
    let n = u32::from(cfg.candidates);
    let mut pairs: Vec<(u32, u64)> = Vec::new();
    for j in 0..cfg.sims {
        let pair = (j % n, world_seed(super::SEED, world_for(j, n, cfg.worlds)));
        assert!(
            !pairs.contains(&pair),
            "root {i}: {pair:?} repeats at simulation {j}"
        );
        pairs.push(pair);
    }
    assert_eq!(pairs.len(), cfg.sims as usize, "root {i}: 12 pairs");
}
