//! (p) progressive widening in candidate order (`Config::prior_top_k`,
//! `Config::widen_visits`): a node starts with its first `k` candidates and
//! admits each later one as its visits grow, never a hard cut (gorge's
//! `PriorTopK` without a learned prior; owner 12-04 "prior OK, but don't go
//! 100% prior").
//!
//! The width rule is a function of the node's visits alone ([`width`]), so a
//! hard cut to two candidates — which deepened the tree 10.2 -> 15.5 at 100
//! simulations but changed 3 of 30 choices on the fixture roots — is not what
//! this builds: the tail is reachable, it just waits.

use gx_search::sim::{Config, MAX_CANDIDATES, width};
use gx_search::tree::Searcher;

use super::{SEED, outcome, roots};

/// `Config` at `sims` simulations widening with `k` and `w`.
fn cfg(sims: u32, k: u8, w: u32) -> Config {
    Config {
        sims,
        prior_top_k: k,
        widen_visits: w,
        ..Config::DEFAULT
    }
}

/// The visits the last candidate (`cap`) waits for, from the rule: `w` for the
/// candidate after the first `k`, doubling for each one after.
fn last_need(w: u32, k: usize, cap: usize) -> u64 {
    u64::from(w) << (cap - 1 - k)
}

/// The width rule: one candidate at least, the cap at most, never falling as
/// visits grow, `k` at `v = 0` (every candidate with `k = 0`), and the whole
/// cap once the last candidate's visits arrive.
#[test]
fn width_rule() {
    for k in 0..=3u8 {
        for w in [4u32, 8] {
            for cap in [2usize, 3, 6] {
                let kk = usize::from(k).min(cap);
                let mut last = 0usize;
                for v in 0..=200u32 {
                    let x = width(v, k, w, cap);
                    assert!(
                        (1..=cap).contains(&x),
                        "width {x} outside 1..={cap} at v {v}, k {k}, w {w}"
                    );
                    assert!(
                        x >= last || k == 0,
                        "width fell from {last} to {x} at v {v}, k {k}, w {w}, cap {cap}"
                    );
                    if v == 0 {
                        let want = if kk == 0 { cap } else { kk };
                        assert_eq!(x, want, "width at v 0, k {k}, w {w}, cap {cap}");
                    }
                    if kk >= cap {
                        assert_eq!(x, cap, "a k at the cap is the cap, v {v}");
                    }
                    if kk > 0 && kk < cap && u64::from(v) >= last_need(w, kk, cap) {
                        assert_eq!(
                            x, cap,
                            "width not the cap at v {v}, k {k}, w {w}, cap {cap}"
                        );
                    }
                    last = x;
                }
            }
        }
    }
    assert_eq!(width(0, 2, 8, 6), 2, "the first k candidates");
    assert_eq!(width(7, 2, 8, 6), 2, "the third waits for 8 visits");
    assert_eq!(width(8, 2, 8, 6), 3);
    assert_eq!(width(16, 2, 8, 6), 4);
    assert_eq!(width(32, 2, 8, 6), 5);
    assert_eq!(width(64, 2, 8, 6), 6);
    assert_eq!(width(0, 0, 8, 6), 6, "widening off offers every candidate");
    assert_eq!(width(0, 9, 8, 6), 6, "a k past the cap is the cap");
}

/// The tail is reachable: at 400 simulations with `prior_top_k: 2` the root —
/// which every scored simulation visits — has its whole candidate list as
/// edges, and nodes that earned the last candidate's visits have more than
/// `k` edges. A hard cut to `k` fails the root.
#[test]
fn widening_reaches_the_tail_shard_d() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let k = 2u8;
    let w = 8u32;
    let cfg = cfg(400, k, w);
    let cap = usize::from(cfg.candidates);
    let need = last_need(w, usize::from(k), cap);
    let mut s = Searcher::new(fx.program());
    let (mut wide_roots, mut nodes, mut past_k) = (0u32, 0u32, 0u32);
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let t = s.tree();
        let root_edges = usize::from(t.node(0).n_edges);
        assert_eq!(
            root_edges,
            usize::from(o.root_n).min(cap),
            "root {i} ({}): the root shut a candidate out: {o:?}",
            r.label
        );
        if usize::from(o.root_n) > usize::from(k) {
            wide_roots += 1;
        }
        assert!(
            u64::from(t.node(0).visits) >= need,
            "root {i} ({}): {} visits, the last candidate needs {need}",
            r.label,
            t.node(0).visits
        );
        for node in 1..t.len() {
            let n = t.node(node);
            if u64::from(n.visits) < need {
                continue;
            }
            nodes += 1;
            if usize::from(n.n_edges) > usize::from(k) {
                past_k += 1;
            }
        }
    }
    assert!(
        wide_roots > 0,
        "no root offered more than {k} candidates: the test proves nothing"
    );
    assert!(
        nodes > 0,
        "no node but the root earned {need} visits: the test proves nothing"
    );
    assert!(
        past_k > 0,
        "no node reached past the first {k} candidates at {need} visits"
    );
    eprintln!(
        "widen: (p) {past_k} of {nodes} nodes at {need}+ visits admitted candidates past the first {k}"
    );
}

/// Report only: `prior_top_k` 0, 2, 3 x `widen_visits` 4, 8, 16 at 100 and 400
/// simulations over the fixture roots and four seeds — mean max depth, the
/// searching seat's node count, and agreement with the `prior_top_k: 0`
/// 1,600-simulation reference, plus how often that reference's choice is
/// outside the first `k` candidates at the root.
///
/// By hand: `cargo test --release -p gx-search --test tests widen_report --
/// --ignored --nocapture`.
#[test]
#[ignore = "report: run with --ignored --nocapture; the lane's PR body carries its table"]
fn widen_report() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let all: Vec<&roots::Root> = fx.all().collect();
    let mut s = Searcher::new(fx.program());
    // The reference: widening off, the full budget. Its choice, and how far
    // down the candidate order it sits (the edge with the most visits, ties to
    // the first: the root's own rule).
    let mut reference: Vec<(u16, usize)> = Vec::with_capacity(4 * all.len());
    for k in 0..4 {
        for r in &all {
            let o = outcome(&mut s, r, fx.program(), SEED + k, &cfg(1600, 0, 8));
            let mut best = 0usize;
            for i in 1..usize::from(o.root_n).min(MAX_CANDIDATES) {
                if o.root_visits[i] > o.root_visits[best] {
                    best = i;
                }
            }
            reference.push((o.choice, best));
        }
    }
    eprintln!("widen: (p) report — k  w  sims  agree  depth  own-nodes  ref-outside-k");
    for pk in [0u8, 2, 3] {
        for wv in [4u32, 8, 16] {
            for sims in [100u32, 400] {
                let (mut agree, mut runs, mut outside) = (0u32, 0u32, 0u32);
                let (mut depth, mut own) = (0u64, 0u64);
                for k in 0..4 {
                    for (i, r) in all.iter().enumerate() {
                        let o = outcome(&mut s, r, fx.program(), SEED + k, &cfg(sims, pk, wv));
                        let (ref_choice, ref_index) = reference[k as usize * all.len() + i];
                        if o.choice == ref_choice {
                            agree += 1;
                        }
                        if usize::from(pk) > 0 && ref_index >= usize::from(pk) {
                            outside += 1;
                        }
                        runs += 1;
                        depth += u64::from(o.max_depth);
                        let seat = r.dec.answerer;
                        let t = s.tree();
                        own += (0..t.len()).filter(|&n| t.node(n).seat == seat).count() as u64;
                    }
                }
                eprintln!(
                    "widen: (p) {pk} {wv} {sims} {agree}/{runs} {:.1} {} {outside}",
                    depth as f64 / f64::from(runs),
                    own / u64::from(runs)
                );
                assert!(runs > 0, "the report ran nothing");
            }
        }
    }
}
