//! (g) Fairness, end to end (SR1B's (c), with the tree searcher): what the searching seat cannot see cannot change
//! what the search does, in every world it builds.
//!
//! For every arm of `arms` (a `Config` each; every arm chunk adds its row),
//! every root, its seeds and three permutations of the
//! identities hidden from the searching seat — each owner's hidden slots
//! permuted among themselves, the header generator overwritten and the hidden
//! links rewritten (SR3B's `P(R)`) — the `Outcome` is identical. The negative
//! control permutes identities the searching seat *does* know (its own hand
//! against its own library): at least one root's outcome must move, which is
//! what shows the test can see a change at all.
//!
//! Every run here reads its views from a zeroed `derived`, so an edited root
//! is never read through the unedited position's cache.

use gx_search::sim::leaf::{Leaf, Weights};
use gx_search::sim::{Config, Never, Root, SearchCtx, Settle};
use gx_search::tree::{Outcome, Searcher};

use super::perm;
use super::roots;

const SEEDS: [u64; 3] = [0x5eed_1111, 0x5eed_2222, 0x5eed_3333];
const PERMS: u64 = 3;
/// Simulations per run: the fairness property is about which world a
/// simulation plays, not how many it plays.
const SIMS: u32 = 32;

/// The arms the property is checked under (evalmix plan 3.4): a name, a
/// `Config` and its seeds. The first row is the default: every seed, and the
/// negative control. The others run one seed.
fn arms() -> [(&'static str, Config, &'static [u64]); 4] {
    let base = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    [
        ("default", base, &SEEDS),
        (
            "held worlds",
            Config {
                worlds: 4,
                world_seeds: true,
                node_cache: 64,
                ..base
            },
            &SEEDS[..1],
        ),
        (
            "tt, plans, opponents, skip",
            Config {
                tt: true,
                payment_plans: 3,
                opponent_limit: 2,
                skip_pass: true,
                ..base
            },
            &SEEDS[..1],
        ),
        (
            "counted leaf, turn settle",
            Config {
                leaf: Leaf::Weighted(Weights::COUNTED),
                leaf_settle: Settle::Turns(1),
                ..base
            },
            &SEEDS[..1],
        ),
    ]
}

/// Every (arm index, arm, config, seed) run, arm by arm.
fn runs() -> impl Iterator<Item = (usize, &'static str, Config, u64)> {
    arms()
        .into_iter()
        .enumerate()
        .flat_map(|(a, (arm, cfg, seeds))| seeds.iter().map(move |&seed| (a, arm, cfg, seed)))
}

#[test]
fn what_the_searching_seat_cannot_see_cannot_change_the_outcome_shard_f() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut s = Searcher::new(fx.program());
    // The table's only allocation; an arm without `tt` leaves it unread.
    s.tt_reserve(4096);
    let mut known_moved = 0;
    let mut hidden_cases = 0;
    for (i, r) in fx.all().enumerate() {
        let seat = r.dec.answerer;
        let d = perm::fresh();
        for (a, arm, cfg, seed) in runs() {
            let root = Root::new(&r.g, &d, fx.program(), r.dec, &r.codes);
            let straight = s.run(&root, &SearchCtx { seed }, &cfg, &mut Never);
            assert!(straight.sims > 0, "{arm}: root {i}: no simulations");
            for k in 0..PERMS {
                let p = perm::perturb(&r.g, seat, k);
                let root = Root::new(&p, &d, fx.program(), r.dec, &r.codes);
                let hidden = s.run(&root, &SearchCtx { seed }, &cfg, &mut Never);
                hidden_cases += 1;
                assert_eq!(
                    straight, hidden,
                    "{arm}: root {i} ({}), seat {seat}, seed {seed:#x}, permutation {k}: \
                     the outcome moved with what the seat cannot see",
                    r.label
                );
            }
            if a > 0 {
                continue;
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
        "tree: (g) {} roots x {} arm seeds x {PERMS} hidden permutations = {hidden_cases} cases, 0 differences; \
         the known permutation moved {known_moved} of {} default outcomes",
        fx.all().count(),
        runs().count(),
        fx.all().count() * SEEDS.len(),
    );
    assert!(
        known_moved > 0,
        "the negative control never moved an outcome: the test cannot see a change"
    );
}
