//! (g) Fairness, end to end (SR1B's (c), with the tree searcher): what the searching seat cannot see cannot change
//! what the search does, in every world it builds.
//!
//! For every root, three decision seeds and three permutations of the
//! identities hidden from the searching seat — each owner's hidden slots
//! permuted among themselves, the header generator overwritten and the hidden
//! links rewritten (SR3B's `P(R)`) — the `Outcome` is identical. The negative
//! control permutes identities the searching seat *does* know (its own hand
//! against its own library): at least one root's outcome must move, which is
//! what shows the test can see a change at all.
//!
//! Every run here reads its views from a zeroed `derived`, so an edited root
//! is never read through the unedited position's cache.

use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::{Outcome, Searcher};

use super::perm;
use super::roots;

const SEEDS: [u64; 3] = [0x5eed_1111, 0x5eed_2222, 0x5eed_3333];
const PERMS: u64 = 3;
/// Simulations per run: the fairness property is about which world a
/// simulation plays, not how many it plays.
const SIMS: u32 = 32;

fn cfg() -> Config {
    Config {
        sims: SIMS,
        ..Config::DEFAULT
    }
}

#[test]
fn what_the_searching_seat_cannot_see_cannot_change_the_outcome() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = cfg();
    let mut s = Searcher::new(fx.program());
    let mut known_moved = 0;
    let mut hidden_cases = 0;
    for (i, r) in fx.all().enumerate() {
        let seat = r.dec.answerer;
        let d = perm::fresh();
        for &seed in &SEEDS {
            let root = Root::new(&r.g, &d, fx.program(), r.dec, &r.codes);
            let straight = s.run(&root, &SearchCtx { seed }, &cfg, &mut Never);
            assert!(straight.sims > 0, "root {i}: no simulations");
            for k in 0..PERMS {
                let p = perm::perturb(&r.g, seat, k);
                let root = Root::new(&p, &d, fx.program(), r.dec, &r.codes);
                let hidden = s.run(&root, &SearchCtx { seed }, &cfg, &mut Never);
                hidden_cases += 1;
                assert_eq!(
                    straight, hidden,
                    "root {i} ({}), seat {seat}, seed {seed:#x}, permutation {k}: \
                     the outcome moved with what the seat cannot see",
                    r.label
                );
            }
            let known = perm::perturb_known(&r.g, seat);
            let root = Root::new(&known, &d, fx.program(), r.dec, &r.codes);
            let seen: Outcome = s.run(&root, &SearchCtx { seed }, &cfg, &mut Never);
            if seen != straight {
                known_moved += 1;
            }
        }
    }
    eprintln!(
        "tree: (g) {} roots x {} seeds x {PERMS} hidden permutations = {hidden_cases} cases, 0 differences; \
         the known permutation moved {known_moved} of {} outcomes",
        fx.all().count(),
        SEEDS.len(),
        fx.all().count() * SEEDS.len(),
    );
    assert!(
        known_moved > 0,
        "the negative control never moved an outcome: the test cannot see a change"
    );
}
