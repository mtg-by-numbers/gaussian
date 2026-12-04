//! (s) opponent narrowing (`Config::opponent_nodes`, `Config::opponent_limit`):
//! with opponents' points never nodes, or narrowed to the base answer, every
//! node of the tree is the searching seat's (SRCH-N2).
//!
//! `opponent_nodes: false` stops a walk at the searching seat's points only,
//! so the base policy answers the opponents. `opponent_limit: 1` leaves an
//! opponent's point a single candidate, which the tree applies without a node:
//! the same tree shape by another route. Defaults (`true`, 6) are main.

use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::Searcher;

use super::{SEED, outcome, roots};

/// `Config` at `sims` simulations with the opponent settings given.
fn cfg(sims: u32, nodes: bool, limit: u8) -> Config {
    Config {
        sims,
        opponent_nodes: nodes,
        opponent_limit: limit,
        ..Config::DEFAULT
    }
}

/// Nodes of the last tree that act for a seat other than `seat` (terminal and
/// capped nodes act for nobody).
fn foreign(s: &Searcher<'_>, seat: u8) -> usize {
    let t = s.tree();
    (0..t.len())
        .filter(|&n| {
            let a = t.node(n).seat;
            a != seat && !t.node(n).leaf()
        })
        .count()
}

/// Nodes of the last tree that act for `seat`.
fn own(s: &Searcher<'_>, seat: u8) -> usize {
    let t = s.tree();
    (0..t.len()).filter(|&n| t.node(n).seat == seat).count()
}

/// With opponents' nodes off, every node but a terminal or capped one is the
/// root's answerer's; with them on there are opponents' nodes to remove.
#[test]
fn opponents_off_makes_only_own_nodes() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut s = Searcher::new(fx.program());
    let (mut on_foreign, mut off_nodes) = (0usize, 0usize);
    for (i, r) in fx.all().enumerate() {
        let seat = r.dec.answerer;
        outcome(&mut s, r, fx.program(), SEED, &cfg(100, true, 6));
        on_foreign += foreign(&s, seat);
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg(100, false, 6));
        assert_eq!(
            foreign(&s, seat),
            0,
            "root {i} ({}): an opponent's node with opponent_nodes off: {o:?}",
            r.label
        );
        off_nodes += own(&s, seat);
    }
    assert!(
        on_foreign > 0,
        "no opponent node with the arm on: the test proves nothing"
    );
    assert!(off_nodes > 0, "no own node with the arm off");
}

/// A limit of one is a single-candidate point at an opponent, so no node
/// belongs to an opponent (the shape of `opponent_nodes: false`); a limit of
/// two keeps some, and the default limit is the cap.
#[test]
fn opponent_limit_one_is_off_for_the_tree_shape() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut s = Searcher::new(fx.program());
    let mut two = 0usize;
    for (i, r) in fx.all().enumerate() {
        let seat = r.dec.answerer;
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg(100, true, 1));
        assert_eq!(
            foreign(&s, seat),
            0,
            "root {i} ({}): an opponent's node with opponent_limit 1: {o:?}",
            r.label
        );
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg(100, true, 2));
        let t = s.tree();
        // An opponent's node offers at most two edges.
        for n in 0..t.len() {
            let node = t.node(n);
            if node.seat != seat && !node.leaf() {
                assert!(
                    node.n_edges <= 2,
                    "root {i} ({}): an opponent node with {} edges at limit 2: {o:?}",
                    r.label,
                    node.n_edges
                );
            }
        }
        two += foreign(&s, seat);
    }
    assert!(
        two > 0,
        "no opponent node at limit 2: the test proves nothing"
    );
}

/// The defaults are main: an explicit `true`/6 gives the default's outcome.
#[test]
fn opponent_defaults_are_unchanged() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    assert_eq!(usize::from(Config::DEFAULT.opponent_limit), MAX_CANDIDATES);
    assert_eq!(
        cfg(48, true, 6),
        Config {
            sims: 48,
            ..Config::DEFAULT
        }
    );
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let a = outcome(&mut s, r, fx.program(), SEED, &cfg(48, true, 6));
        let b = outcome(
            &mut s,
            r,
            fx.program(),
            SEED,
            &Config {
                sims: 48,
                ..Config::DEFAULT
            },
        );
        assert_eq!(a, b, "root {i} ({}): the defaults moved", r.label);
    }
}

/// Report only: `opponent_nodes` true/false x `opponent_limit` 6, 3, 2 at 100
/// and 400 simulations over the fixture roots and four seeds: the searching
/// seat's node count, mean max depth, and agreement with the default
/// 1,600-simulation reference.
///
/// By hand: `cargo test --release -p gx-search --test tree opponent_report --
/// --ignored --nocapture`.
#[test]
#[ignore = "report: run with --ignored --nocapture; the lane's PR body carries its table"]
fn opponent_report() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let all: Vec<&roots::Root> = fx.all().collect();
    let mut s = Searcher::new(fx.program());
    let mut reference: Vec<u16> = Vec::with_capacity(4 * all.len());
    for k in 0..4 {
        for r in &all {
            let o = outcome(&mut s, r, fx.program(), SEED + k, &cfg(1600, true, 6));
            reference.push(o.choice);
        }
    }
    eprintln!("opp: (s) report — nodes  limit  sims  agree  depth  own-nodes  opp-nodes");
    for nodes in [true, false] {
        for limit in [6u8, 3, 2] {
            if !nodes && limit != 6 {
                continue;
            }
            for sims in [100u32, 400] {
                let (mut agree, mut runs, mut depth) = (0u32, 0u32, 0u64);
                let (mut mine, mut theirs) = (0u64, 0u64);
                for k in 0..4 {
                    for (i, r) in all.iter().enumerate() {
                        let c = cfg(sims, nodes, limit);
                        let o = outcome(&mut s, r, fx.program(), SEED + k, &c);
                        agree += u32::from(o.choice == reference[k as usize * all.len() + i]);
                        runs += 1;
                        depth += u64::from(o.max_depth);
                        mine += own(&s, r.dec.answerer) as u64;
                        theirs += foreign(&s, r.dec.answerer) as u64;
                    }
                }
                eprintln!(
                    "opp: (s) {nodes} {limit} {sims} {agree}/{runs} {:.1} {} {}",
                    depth as f64 / f64::from(runs),
                    mine / u64::from(runs),
                    theirs / u64::from(runs)
                );
                assert!(runs > 0, "the report ran nothing");
            }
        }
    }
}
