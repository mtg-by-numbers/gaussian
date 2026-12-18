//! A priority mana ability is never a searched candidate (D1 (b)): the base
//! policy pays mana, and activating one keeps priority, so an edge for it
//! spends the simulation without ever reaching the opponents' actions. A
//! point it leaves one candidate is played without asking the base.

use std::cell::Cell;

use gx_core::control::DecisionKind;
use gx_core::legal::{class, class_of};
use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx as PolCtx, Heuristic, Info, Policy};

use super::{GATE, outcome, roots};
use gx_search::sim::{Config, MAX_CANDIDATES, Never, Root, SearchCtx, Settle};
use gx_search::tree::Searcher;
use gx_search::tree::key::{Cands, candidates, sole};
use gx_state::scratch::n4::Scratch;

/// The candidates' keys as classes, for a message.
fn classes(c: &Cands) -> Vec<u8> {
    c.keys().map(|k| k.class()).collect()
}

/// The manager root: a priority list holding a pass and a mana ability.
fn mana_root(fx: &roots::Fixture) -> &roots::Root {
    let r = &fx.mana;
    assert!(
        r.codes.iter().any(|&c| class_of(c) == class::MANA)
            && r.codes.iter().any(|&c| class_of(c) == class::PASS),
        "{}: the root holds no mana ability beside a pass",
        r.label
    );
    r
}

/// The candidates of the root hold no mana ability, whichever code leads.
#[test]
fn a_priority_mana_ability_is_not_a_candidate() {
    let Some(fx) = roots::build() else {
        return;
    };
    let r = mana_root(&fx);
    let seat = r.dec.answerer;
    let pass = r
        .codes
        .iter()
        .position(|&c| class_of(c) == class::PASS)
        .unwrap();
    let mana = r
        .codes
        .iter()
        .position(|&c| class_of(c) == class::MANA)
        .unwrap();
    assert_eq!(sole(&r.codes), Some(pass as u16), "{}", r.label);
    for (label, base) in [("pass leads", pass), ("mana leads", mana)] {
        let c = candidates(
            &r.g,
            &r.dec,
            seat,
            &r.codes,
            base as u16,
            MAX_CANDIDATES,
            Config::DEFAULT.edge_state,
        );
        assert!(
            c.as_slice().iter().all(|c| c.key.class() != class::MANA),
            "{} ({label}): a mana ability is a candidate: {:?}",
            r.label,
            classes(&c)
        );
        // The filter leaves at least one edge, and it is the pass.
        assert_eq!(c.n, 1, "{} ({label}): {:?}", r.label, classes(&c));
        assert_eq!(
            r.codes[usize::from(c.c[0].code)],
            r.codes[pass],
            "{} ({label}): the kept edge is not the pass",
            r.label
        );
    }
}

/// No edge of any root's tree is a mana ability, and a root the filter leaves
/// one candidate for plays the base answer instead of searching.
#[test]
fn a_priority_mana_ability_is_not_an_edge() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 32,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut s, r, fx.program(), super::SEED, &cfg);
        for k in 0..usize::from(o.root_n) {
            assert_ne!(
                o.root_keys[k].class(),
                class::MANA,
                "root {i} ({}): root edge {k} is a mana ability: {o:?}",
                r.label
            );
        }
        for n in 0..s.tree().len() {
            for e in s.tree().edges_of(n) {
                let key = s.tree().edge(e).key;
                assert_ne!(
                    key.class(),
                    class::MANA,
                    "root {i} ({}): node {n}'s edge {e} is a mana ability",
                    r.label
                );
            }
        }
    }
    let r = mana_root(&fx);
    let o = outcome(&mut s, r, fx.program(), super::SEED, &cfg);
    assert_eq!(o.root_n, 1, "{}: {o:?}", r.label);
    assert_eq!(o.choice, o.base, "{}: {o:?}", r.label);
    assert!(
        !o.searched,
        "{}: a one-candidate root was searched",
        r.label
    );
}

thread_local! {
    /// This thread's asks at a priority list of two or more codes of which
    /// one is not a mana ability.
    static ONE_CODE_ASKS: Cell<u32> = const { Cell::new(0) };
}

/// The heuristic, counting its asks at one-code priority lists.
#[derive(Clone)]
struct Counting(Heuristic);

impl Policy for Counting {
    fn info(&self) -> &'static Info {
        self.0.info()
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.0.reset(seed, seat);
    }
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &PolCtx) -> u16 {
        if p.kind == DecisionKind::Priority && p.codes.len() >= 2 && sole(p.codes).is_some() {
            ONE_CODE_ASKS.with(|n| n.set(n.get() + 1));
        }
        self.0.choose(v, p, cx)
    }
    fn forced(&mut self, kind: DecisionKind) -> bool {
        self.0.forced(kind)
    }
}

/// The asks at one-code priority lists over every root whose own list is
/// not one, at `cfg` with every seat's points searched and no leaf settle,
/// so only a tree point asks at such a list.
fn one_code_asks(fx: &roots::Fixture, skip_pass: bool, payment_plans: u8) -> u32 {
    let cfg = Config {
        sims: 16,
        leaf_settle: Settle::None,
        opponent_nodes: true,
        skip_pass,
        payment_plans,
        ..Config::DEFAULT
    };
    let mut s = Searcher::with_policy(fx.program(), Counting(Heuristic::new()));
    ONE_CODE_ASKS.with(|n| n.set(0));
    for r in fx.all().filter(|r| sole(&r.codes).is_none()) {
        let root = Root::new(&r.g, &r.d, fx.program(), r.dec, &r.codes);
        let o = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
        assert_eq!(o.failures(), 0, "{}: {o:?}", r.label);
    }
    ONE_CODE_ASKS.with(Cell::get)
}

/// A tree point whose list has one code that is not a priority mana ability
/// asks the base nothing (with `skip_pass` off or on, since `skip_pass` only
/// fires at two or more candidates); with `payment_plans > 1`, which reads
/// the base, the same roots do reach such points and ask there.
#[test]
fn a_one_code_point_asks_nothing() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    assert_eq!(one_code_asks(&fx, false, 1), 0);
    assert_eq!(one_code_asks(&fx, true, 1), 0);
    assert!(
        one_code_asks(&fx, false, 2) > 0,
        "no simulation reached a one-code point"
    );
}

/// A root whose only candidate is the pass is answered by `answer_sole` with
/// the outcome `run` gives (same choice, base and every counter), with the
/// root recorded in the repeat history the same way, the guard on or off.
#[test]
fn a_sole_pass_is_answered_as_a_run_does() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let r = mana_root(&fx);
    let cfg = Config {
        sims: 32,
        ..Config::DEFAULT
    };
    for guard in [false, true] {
        for seed in [super::SEED, 3, 99] {
            let cx = SearchCtx { seed };
            let new = || {
                let s = Searcher::new(fx.program());
                if guard { s.with_repeat_guard() } else { s }
            };
            let (mut a, mut b) = (new(), new());
            // Twice over one searcher: the second pass sees the history the
            // first left, so a banned base answer is led to the pass.
            for round in 0..2 {
                let want = outcome(&mut a, r, fx.program(), seed, &cfg);
                let (mut g, mut d) = (r.g.clone(), r.d.clone());
                let mut x = Box::new(Scratch::ZERO);
                let live = (&mut *g, &mut *d, &mut *x);
                let got = b
                    .answer_sole(live, &r.dec, &r.codes, &cx, &cfg)
                    .expect("a sole pass is answered");
                assert_eq!(got, want, "guard {guard}, seed {seed}, round {round}");
            }
        }
    }
}

/// Roots that are not a sole pass (and a declaration, a target) are not
/// answered by `answer_sole`.
#[test]
fn only_a_sole_pass_is_answered_without_a_world() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config::DEFAULT;
    let cx = SearchCtx { seed: super::SEED };
    let mut s = Searcher::new(fx.program());
    for r in fx.all().chain([&fx.attack, &fx.target]) {
        let (mut g, mut d) = (r.g.clone(), r.d.clone());
        let mut x = Box::new(Scratch::ZERO);
        let got = s.answer_sole((&mut *g, &mut *d, &mut *x), &r.dec, &r.codes, &cx, &cfg);
        assert!(got.is_none(), "{}: answered without a search", r.label);
    }
}
