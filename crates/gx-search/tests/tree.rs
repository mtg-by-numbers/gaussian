//! `tree`: the search tree over real four-seat Commander roots (the game of
//! `tests/sim.rs`, eight roots, plus the first decision of an attack
//! declaration and a target decision), and what it must hold:
//! - (a) candidate order is a function of the key set: shuffled lists give
//!   the same keys;
//! - (b) root keys are the same in every world of a root;
//! - (c) the same inputs give the same `Outcome`, in a fresh searcher too;
//! - (d) root visits sum to the scored simulations, and `nodes <= sims + 2`;
//! - (e) seat rotation of a hand-built tree rotates its sums and keeps its
//!   selections (`tree/hand.rs`);
//! - (f) an opponent node picks its own best, not the searching seat's
//!   (`tree/hand.rs`, lesson B1);
//! - (g) fairness end to end, with its negative control (`tree/fair.rs`);
//! - (h) a first run allocates only in `search.node`, within the signed
//!   formula, and a second run allocates nothing (`tree/cost.rs`);
//! - (i) a declaration root's candidates are macro variants and `macro_step`
//!   plays them (`tree/macro_root.rs`);
//! - (j) 100 simulations of every root fit the test budget (`tree/cost.rs`);
//! - (k) a priority mana ability is never a candidate or an edge, and a root
//!   it empties to one candidate plays the base answer, and a point it
//!   empties to one candidate asks the base nothing (`tree/mana.rs`);
//! - (l) the exact gap stop never changes a choice and skips about 40% of the
//!   simulations (`tree/gap.rs`);
//! - (m) a diverged simulation adds a sibling child whose value reaches the
//!   edge's Q, and with the rule off the lost visits are the diverged count
//!   (`tree/sibling.rs`);
//! - (n) a search deals each held world once and copies it after, the copy
//!   plays exactly as a rebuilt world, and the ring allocates only when a
//!   search starts (`tree/held.rs`);
//! - (o) the transposition table behind `Config::tt`: off is main, on links
//!   transpositions and still adds up, and `backup_path` is `backup`
//!   (`tree/tt.rs`);
//! - (p) a leaf settle scores no leaf on a stack under `Settle::Stack`, and the
//!   mode off is today (`tree/settle.rs`);
//! - (q) progressive widening starts a node at `prior_top_k` candidates and
//!   admits the tail as its visits grow (`tree/widen.rs`);
//! - (r) two same-card permanents of which the actor sees a different public
//!   state are two edges, one public state is one edge, the digest is the same
//!   in every world, and `edge_state: false` is main's keys
//!   (`tree/key_state.rs`);
//! - (s) behind `Config::payment_plans`, a lead cast gets up to two more
//!   payment plans as macro edges keyed by their leftover signature, playing
//!   one pre-taps its sources and casts, two identical sources are one plan,
//!   and the default is main (`tree/pay.rs`);
//! - (t) the tree walks with `hbot` and its card facts: same `Outcome` twice,
//!   allocation-free once sized, no failed simulation (`tree/walk_policy.rs`);
//! - (u) the evaluator of `Leaf::Mix` is the played leaf bit for bit, and a
//!   search under it is the search under `Leaf::Played` (`tree/leaf_mix.rs`);
//! - (v) a net's `value` head as a signal: at weight 0 the default bit for
//!   bit, at a weight the same at every SIMD level (`tree/leaf_net.rs`);
//! - (w) a net's `policy` head as the tree's prior: the same at every SIMD
//!   level, allocation-free once sized, value and prior from one `eval`,
//!   refusals by name (`tree/prior_net.rs`).
//!
//! Opponent narrowing and `skip_pass` are in their own target,
//! `tests/tree_opts.rs`, so neither target passes the test-time gate.
//!
//! Every test that runs a tree takes [`GATE`] for reading; the allocation
//! tests take it for writing, because the scope counters they read are
//! process-wide.

gx_alloc::install!();

#[path = "tree/cand_order.rs"]
mod cand_order;
#[path = "tree/cand_random.rs"]
mod cand_random;
#[path = "tree/cost.rs"]
mod cost;
#[path = "tree/fair.rs"]
mod fair;
#[path = "tree/follow.rs"]
mod follow;
#[path = "tree/gap.rs"]
mod gap;
#[path = "tree/hand.rs"]
mod hand;
#[path = "tree/held.rs"]
mod held;
#[path = "tree/key_state.rs"]
mod key_state;
#[path = "tree/leaf_mix.rs"]
mod leaf_mix;
#[path = "tree/leaf_net.rs"]
mod leaf_net;
#[path = "tree/leaf_played.rs"]
mod leaf_played;
#[path = "tree/macro_root.rs"]
mod macro_root;
#[path = "tree/mana.rs"]
mod mana;
#[path = "tree/pay.rs"]
mod pay;
#[path = "tree/perm.rs"]
mod perm;
#[path = "tree/prior_net.rs"]
mod prior_net;
#[path = "tree/roots.rs"]
mod roots;
#[path = "tree/settle.rs"]
mod settle;
#[path = "tree/sibling.rs"]
mod sibling;
#[path = "tree/tt.rs"]
mod tt;
#[path = "tree/walk_policy.rs"]
mod walk_policy;
#[path = "tree/widen.rs"]
mod widen;

use std::sync::RwLock;

use gx_search::determinise::{Redeal, world_seed};
use gx_search::sim::{Config, MAX_CANDIDATES, Never, Root, SearchCtx};
use gx_search::tree::key::{Cands, EdgeKey, candidates};
use gx_search::tree::macros::{declaration, macro_candidates};
use gx_search::tree::{Outcome, Searcher};
use gx_state::rng::Xoshiro256;
use gx_view::ce::part::Program;

/// The decision seed every test searches at, unless it says otherwise.
pub const SEED: u64 = 0x5eed_12b2;

/// Serialises the allocation test against every other tree run.
pub static GATE: RwLock<()> = RwLock::new(());

/// The evaluator with the base-policy prior off: the search before D31's
/// default of `base_prior_own = 0.7`, for tests that pin the uniform prior.
pub fn no_base_prior() -> gx_search::eval::Evaluator {
    let mut s = gx_search::eval::Spec::DEFAULT;
    s.set_prior_base(Some(0), Some(0));
    s.resolve()
}

/// A root's tree outcome under `cfg`, with `Never` as the stop.
pub fn outcome(
    s: &mut Searcher<'_>,
    r: &roots::Root,
    program: &dyn Program,
    seed: u64,
    cfg: &Config,
) -> Outcome {
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    s.run(&root, &SearchCtx { seed }, cfg, &mut Never)
}

/// The root candidates of `r` read from store `g` (the root or a world).
fn root_cands(g: &gx_search::determinise::St, r: &roots::Root, codes: &[u32], base: u16) -> Cands {
    if declaration(&r.dec) {
        macro_candidates(g, &r.dec, r.dec.answerer, codes, base, MAX_CANDIDATES)
    } else {
        candidates(
            g,
            &r.dec,
            r.dec.answerer,
            codes,
            base,
            MAX_CANDIDATES,
            Config::DEFAULT.edge_state,
        )
    }
}

fn keys(c: &Cands) -> Vec<EdgeKey> {
    c.keys().collect()
}

/// (a) Five shuffles of each root's list give the same key sequence.
#[test]
fn candidate_order_is_a_function_of_the_key_set() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut rng = Xoshiro256::from_seed(0xa11);
    for (i, r) in fx.all().enumerate() {
        let base = r.codes.len() as u16 / 2;
        let straight = candidates(
            &r.g,
            &r.dec,
            r.dec.answerer,
            &r.codes,
            base,
            MAX_CANDIDATES,
            Config::DEFAULT.edge_state,
        );
        assert!(straight.n >= 1, "root {i} ({}): no candidate", r.label);
        for k in 0..5 {
            let mut idx: Vec<usize> = (0..r.codes.len()).collect();
            for a in (1..idx.len()).rev() {
                let b = rng.below(a as u32 + 1) as usize;
                idx.swap(a, b);
            }
            let shuffled: Vec<u32> = idx.iter().map(|&a| r.codes[a]).collect();
            let sb = idx.iter().position(|&a| a == usize::from(base)).unwrap() as u16;
            let got = candidates(
                &r.g,
                &r.dec,
                r.dec.answerer,
                &shuffled,
                sb,
                MAX_CANDIDATES,
                Config::DEFAULT.edge_state,
            );
            assert_eq!(
                keys(&straight),
                keys(&got),
                "root {i} ({}), shuffle {k}: the candidate keys moved with the list order",
                r.label
            );
            assert_eq!(straight.cut, got.cut, "root {i}, shuffle {k}: the cut");
            for (a, b) in straight.as_slice().iter().zip(got.as_slice()) {
                assert_eq!(
                    r.codes[usize::from(a.code)],
                    shuffled[usize::from(b.code)],
                    "root {i}, shuffle {k}: one key, two actions"
                );
            }
        }
        let mut sorted = keys(&straight)[1..].to_vec();
        sorted.sort();
        assert_eq!(
            sorted,
            keys(&straight)[1..],
            "root {i}: not ascending after the base"
        );
    }
}

/// (b) Root keys are the same in eight worlds of each root.
#[test]
fn root_keys_are_the_same_in_every_world() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut redeal = Redeal::new();
    let mut g = Box::new(gx_search::determinise::St::EMPTY);
    let mut d = Box::new(gx_search::determinise::Dv::ZERO);
    let mut worlds = 0;
    for (i, r) in fx.all().enumerate() {
        let seat = r.dec.answerer;
        let base = 0;
        let at_root = keys(&root_cands(&r.g, r, &r.codes, base));
        for w in 0..8 {
            if redeal
                .world(&r.g, &r.d, &mut g, &mut d, seat, world_seed(SEED, w))
                .is_err()
            {
                continue;
            }
            worlds += 1;
            let in_world = keys(&root_cands(&g, r, &r.codes, base));
            assert_eq!(at_root, in_world, "root {i} ({}), world {w}", r.label);
        }
    }
    assert!(worlds >= 8 * 8, "only {worlds} worlds were built");
}

/// (c) The same inputs, twice, and in a fresh searcher.
#[test]
fn same_inputs_give_the_same_outcome() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 48,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let mut fresh = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let before = Box::new(*r.g);
        let one = outcome(&mut s, r, fx.program(), SEED, &cfg);
        assert!(
            roots::same_store(&before, &r.g),
            "root {i}: the root store changed"
        );
        let two = outcome(&mut s, r, fx.program(), SEED, &cfg);
        assert_eq!(one, two, "root {i} ({}): the same searcher, twice", r.label);
        let elsewhere = outcome(&mut fresh, r, fx.program(), SEED, &cfg);
        assert_eq!(one, elsewhere, "root {i} ({}): a fresh searcher", r.label);
        assert!(one.searched && one.scored > 0, "root {i}: {one:?}");
    }
}

/// (d) Root visits sum to the scored simulations; `nodes <= sims + 2`.
#[test]
fn root_visits_sum_to_the_scored_simulations() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 64,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let visits: u32 = o.root_visits[..usize::from(o.root_n)].iter().sum();
        assert_eq!(visits, o.scored, "root {i} ({}): {o:?}", r.label);
        assert_eq!(s.tree().node(0).visits, o.scored, "root {i}: the root node");
        assert_eq!(o.scored + o.failures(), o.sims, "root {i}: {o:?}");
        assert!(o.nodes <= cfg.sims + 2, "root {i}: {} nodes", o.nodes);
        assert!(o.nodes >= 2, "root {i}: the tree did not grow: {o:?}");
    }
}

/// (R0) `root_q` is the root edge's `Tree::q` for each candidate, the
/// searching seat's value, and the choice is still the most-visited edge;
/// `root_codes` index the legal list, the base answer's first.
#[test]
fn root_q_is_the_root_edges_q() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 64,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let t = s.tree();
        for k in 0..usize::from(o.root_n) {
            let e = t.edges_of(0).find(|&e| t.edge(e).key == o.root_keys[k]);
            let q = e.map_or(0, |e| i64::try_from(t.q(0, e)).expect("a Q16 value"));
            assert_eq!(o.root_q[k], q, "root {i} ({}) candidate {k}", r.label);
            assert!(
                usize::from(o.root_codes[k]) < r.codes.len(),
                "root {i}: {k}"
            );
        }
        assert!(o.root_q[usize::from(o.root_n)..].iter().all(|&q| q == 0));
        // G5b: the base answer is the first candidate, its code the base.
        assert_eq!(o.root_codes[0], o.base, "root {i} ({})", r.label);
    }
}
