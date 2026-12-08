//! (t) The tree walks with any `Policy + Clone` (SRCH-WALK1): `hbot` with its
//! printed card facts attached ([`WithFacts`]) gives the same `Outcome` on two
//! runs and in a fresh searcher, allocates nothing once its slabs are sized,
//! and fails no simulation, at every root. The ignored
//! [`walk_policy_report`] prints what the walk costs and how often it
//! changes the root's choice against the heuristic walk.

use gx_alloc::check;
use gx_encode::facts::CardFacts;
use gx_policy::{Hbot, WithFacts};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;

use super::roots;

/// 100 simulations, the audit's and the pair's budget.
const SIMS: u32 = 100;

fn facts(fx: &roots::Fixture) -> CardFacts {
    let cards = u16::try_from(fx.cmdr.book.len()).expect("a program of cards");
    CardFacts::build(&fx.cmdr.book, cards)
}

#[test]
fn hbot_walk_is_deterministic_and_allocation_free_shard_e() {
    let _g = super::GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let facts = facts(&fx);
    let cfg = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    let cx = SearchCtx { seed: super::SEED };
    let pol = WithFacts::new(Hbot::new(), &facts);
    let mut s = Searcher::with_policy(fx.program(), pol);
    let mut fresh = Searcher::with_policy(fx.program(), pol);
    let mut roots_searched = 0;
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let one = s.run(&root, &cx, &cfg, &mut Never);
        assert!(
            one.searched,
            "root {i} ({}): not searched: {one:?}",
            r.label
        );
        assert_eq!(one.failures(), 0, "root {i} ({}): {one:?}", r.label);
        assert!(one.decisions > 0, "root {i}: the walk played nothing");
        roots_searched += 1;
        // The slabs are sized by the first run; the second is armed.
        let armed = check::arm();
        let two = s.run(&root, &cx, &cfg, &mut Never);
        let unscoped = armed.disarm();
        assert_eq!(
            unscoped, 0,
            "root {i} ({}): the second run allocated",
            r.label
        );
        assert_eq!(one, two, "root {i} ({}): the same searcher, twice", r.label);
        let elsewhere = fresh.run(&root, &cx, &cfg, &mut Never);
        assert_eq!(one, elsewhere, "root {i} ({}): a fresh searcher", r.label);
    }
    assert_eq!(roots_searched, fx.all().count());
}

/// What each walk policy costs and how often the two disagree at the root,
/// over the ten roots at 100 simulations. Report-only.
#[test]
#[ignore = "report only; run with --ignored --nocapture"]
fn walk_policy_report() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let facts = facts(&fx);
    let cfg = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    let cx = SearchCtx { seed: super::SEED };
    let mut heur = Searcher::new(fx.program());
    let mut hbot = Searcher::with_policy(fx.program(), WithFacts::new(Hbot::new(), &facts));
    let (mut h, mut b) = ([0u64; 3], [0u64; 3]);
    let (mut agree, mut roots_n, mut base_agree) = (0u32, 0u32, 0u32);
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let oh = heur.run(&root, &cx, &cfg, &mut Never);
        let ob = hbot.run(&root, &cx, &cfg, &mut Never);
        eprintln!(
            "walk: root {i} ({}): heuristic choice {} nodes {} walked {} replayed {}; \
             hbot choice {} nodes {} walked {} replayed {}",
            r.label,
            oh.choice,
            oh.nodes,
            oh.decisions,
            oh.replayed,
            ob.choice,
            ob.nodes,
            ob.decisions,
            ob.replayed
        );
        for (t, o) in [(&mut h, &oh), (&mut b, &ob)] {
            t[0] += u64::from(o.nodes);
            t[1] += o.decisions;
            t[2] += o.replayed;
        }
        roots_n += 1;
        agree += u32::from(oh.choice == ob.choice);
        base_agree += u32::from(oh.base == ob.base);
    }
    let n = f64::from(roots_n);
    for (name, t) in [("heuristic", h), ("hbot (with facts)", b)] {
        eprintln!(
            "walk: {name}: per search {:.1} nodes, {:.1} decisions walked, {:.1} replayed",
            t[0] as f64 / n,
            t[1] as f64 / n,
            t[2] as f64 / n
        );
    }
    eprintln!(
        "walk: root choice agrees at {agree} of {roots_n} roots (the two walks' base answers \
         agree at {base_agree})"
    );
}
