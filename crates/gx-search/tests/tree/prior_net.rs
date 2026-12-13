//! (w) A net's policy head as the tree's prior (N2, `prior = "net"`): the
//! seeded `mlp/1` test net's `policy` logits over the deciding seat's
//! options, through `softmax_q16` at Q16, as PUCT's `P`.
//!
//! - The same outcomes twice, in a fresh searcher, and at every
//!   `gx_simd::Level` the host has; every searched root has a net prior and
//!   it moves some root's visits; a second run allocates nothing.
//! - With the net's value listed too, a leaf where the searching seat
//!   decides reads value and prior from one `eval`: `value_prior` is
//!   `value` and `prior` bit for bit at every root, and the search shares
//!   leaves.
//! - Refusals by name: a legal list past the policy head's bound, and a
//!   candidate code past the option rows.

use gx_alloc::check;
use gx_infer::mlp::test_net;
use gx_search::eval::{Ask, Evaluator, Net, Prior, PriorError, Spec};
use gx_search::sim::leaf::Leaf;
use gx_search::sim::{CandOrder, Config, Never, Root, SearchCtx};
use gx_search::tree::{Outcome, Searcher};
use gx_simd::Level;
use gx_state::play::scratch::Scratch;

use super::{SEED, roots};

const SIMS: u32 = 32;

fn net(level: Level) -> Net {
    Net::from_bytes(&test_net(7, 4, None), level).expect("the test net loads")
}

/// The default leaf's spec with the test net's prior; with `value`, the
/// net's value listed at weight 1 too.
fn spec(net: Net, value: bool) -> Evaluator {
    let mut s = Spec::DEFAULT;
    s.set_net(Some(net));
    s.set_prior(Prior::Net);
    if value {
        let names = [
            "life",
            "hand",
            "permanents",
            "stats",
            "commander",
            "stack",
            "net:value",
        ];
        s.set_signal_names(&names).expect("signals");
        s.set_weights(&[1, 2, 3, 1, -2, 0, 1]).expect("weights");
    }
    s.check_net().expect("a per-seat head");
    s.check_prior().expect("a policy head");
    let e = s.resolve();
    assert!(e.prior_on());
    e
}

fn cfg(leaf: Leaf) -> Config {
    Config {
        sims: SIMS,
        leaf,
        ..Config::DEFAULT
    }
}

/// Every root's outcome under `e` and `c`.
fn outcomes(fx: &roots::Fixture, e: Evaluator, c: &Config) -> Vec<Outcome> {
    let program = fx.program();
    let mut tree = Searcher::new(program).with_eval(e);
    fx.all()
        .map(|r| {
            let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
            tree.run(&root, &SearchCtx { seed: SEED }, c, &mut Never)
        })
        .collect()
}

/// (w) The prior is read, the same at every level, and moves the search.
#[test]
fn a_net_prior_is_the_same_at_every_level() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let c = cfg(Leaf::Played);
    let uniform = outcomes(&fx, super::no_base_prior(), &c);
    let want = outcomes(&fx, spec(net(Level::SCALAR), false), &c);
    assert_eq!(
        outcomes(&fx, spec(net(Level::SCALAR), false), &c),
        want,
        "twice"
    );
    for level in Level::detect().available() {
        assert_eq!(
            outcomes(&fx, spec(net(level), false), &c),
            want,
            "{}",
            level.name()
        );
        println!("N2: level {} = scalar", level.name());
    }
    let (mut nodes, mut priors, mut moved) = (0, 0, 0);
    for (i, (o, u)) in want.iter().zip(&uniform).enumerate() {
        assert_eq!(o.prior_refused, 0, "root {i}: a refused prior");
        assert_eq!(o.failures(), 0, "root {i}");
        if !o.searched {
            continue;
        }
        let n = usize::from(o.root_n);
        let p = &o.root_prior[..n];
        assert!(p.iter().all(|&x| x > 0), "root {i}: {p:?}");
        let sum: u32 = p.iter().sum();
        assert!(
            sum.abs_diff(65_536) <= n as u32,
            "root {i}: {p:?} sums {sum}"
        );
        assert!(u.root_prior.iter().all(|&x| x == 0), "root {i}: uniform");
        assert_eq!(u.priors, 0);
        nodes += o.nodes;
        priors += o.priors;
        moved += usize::from(o.root_visits != u.root_visits);
    }
    assert!(
        priors > 0 && priors <= nodes,
        "{priors} priors, {nodes} nodes"
    );
    assert!(moved > 0, "the prior moved no root's visits");
    println!(
        "N2: {} roots, {priors} of {nodes} nodes with a net prior, visits moved at {moved}",
        want.len()
    );
}

/// (w) A run with a net prior allocates nothing once its slabs are held.
#[test]
fn a_net_prior_allocates_nothing_per_node() {
    let _g = super::GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    let level = Level::from_env().expect("GX_SIMD names a tier or is unset");
    let c = cfg(Leaf::Mix);
    let mut tree = Searcher::new(program).with_eval(spec(net(level), true));
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
        let cx = SearchCtx { seed: SEED };
        let first = tree.run(&root, &cx, &c, &mut Never);
        let armed = check::arm();
        let again = tree.run(&root, &cx, &c, &mut Never);
        assert_eq!(armed.disarm(), 0, "root {i}: a net prior run allocated");
        assert_eq!(again, first, "root {i}");
    }
}

/// (w) Value and prior from one `eval` are the two reads' bits, and the
/// search shares them where the searching seat decides.
#[test]
fn value_and_prior_share_one_eval() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    let level = Level::from_env().expect("GX_SIMD names a tier or is unset");
    let (mut one, mut two) = (spec(net(level), true), spec(net(level), true));
    let mut checked = 0;
    for r in fx.all() {
        let seat = r.dec.answerer;
        let n = r.codes.len().min(6);
        let cands: Vec<u16> = (0..n as u16).collect();
        let (mut g1, mut d1) = (Box::new(*r.g), Box::new(*r.d));
        let (mut g2, mut d2) = (Box::new(*r.g), Box::new(*r.d));
        let mut x = Box::new(Scratch::ZERO);
        let (mut p1, mut p2) = ([0u32; 6], [0u32; 6]);
        let ask = |out| Ask {
            dec: &r.dec,
            codes: &r.codes,
            cands: &cands,
            out,
        };
        let (v1, r1) = one.value_prior(&mut g1, &mut d1, program, &mut x, seat, ask(&mut p1[..n]));
        let v2 = two.value(&mut g2, &mut d2, program, &mut x, seat);
        let r2 = two.prior(&mut g2, &mut d2, program, &mut x, ask(&mut p2[..n]));
        assert_eq!((v1, r1, p1), (v2, r2, p2), "{}", r.label);
        assert_eq!(r1, Ok(()), "{}", r.label);
        checked += 1;
    }
    let c = Config {
        leaf_settle: gx_search::sim::Settle::None,
        ..cfg(Leaf::Mix)
    };
    let o = outcomes(&fx, spec(net(level), true), &c);
    let shared: u32 = o.iter().map(|o| o.prior_shared).sum();
    assert!(shared > 0, "no leaf shared its eval");
    println!("N2: value_prior = value + prior at {checked} roots; {shared} leaves shared an eval");
}

/// (w) A legal list past the policy head's bound, and a candidate past the
/// option rows, are refused by name.
#[test]
fn prior_refusals_name_what_they_refuse() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    let mut e = spec(net(Level::SCALAR), false);
    let r = fx.all().next().expect("a root");
    let (mut g, mut d) = (Box::new(*r.g), Box::new(*r.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut p = [0u32; 1];
    let long = vec![r.codes[0]; 1025];
    let got = e.prior(
        &mut g,
        &mut d,
        program,
        &mut x,
        Ask {
            dec: &r.dec,
            codes: &long,
            cands: &[0],
            out: &mut p,
        },
    );
    assert_eq!(
        got,
        Err(PriorError::Options {
            n: 1025,
            most: 1024
        })
    );
    let m = got.unwrap_err().to_string();
    assert!(
        m.contains("options over the net's bound") && m.contains("1025"),
        "{m}"
    );
    let past = r.codes.len() as u16;
    let got = e.prior(
        &mut g,
        &mut d,
        program,
        &mut x,
        Ask {
            dec: &r.dec,
            codes: &r.codes,
            cands: &[past],
            out: &mut p,
        },
    );
    assert_eq!(
        got,
        Err(PriorError::Code {
            code: past,
            rows: r.codes.len()
        })
    );
    let mut u = Evaluator::default();
    let got = u.prior(
        &mut g,
        &mut d,
        program,
        &mut x,
        Ask {
            dec: &r.dec,
            codes: &r.codes,
            cands: &[0],
            out: &mut p,
        },
    );
    assert_eq!(got, Err(PriorError::NoPolicy));
}

/// (w) With `prior = "net"` and progressive widening (`prior_top_k > 0`),
/// the tree reveals candidates in descending net-prior order (ties to
/// candidate order) and populates `Outcome::root_prior`; uniform widening
/// stays in candidate order.
#[test]
fn net_prior_orders_progressive_widening() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    let k = 2usize;
    let c = Config {
        sims: 4,
        prior_top_k: k as u8,
        widen_visits: 16,
        leaf: Leaf::Played,
        ..Config::DEFAULT
    };
    let mut wide_checked = 0usize;
    let mut reordered = 0usize;
    // Try two deterministic test-net seeds so we are guaranteed to observe a
    // root whose top-k by net prior differs from candidate indices [0, 1].
    for net_seed in [7u64, 11] {
        let n = Net::from_bytes(&test_net(net_seed, 4, None), Level::SCALAR).expect("test net");
        let mut net_tree = Searcher::new(program).with_eval(spec(n, false));
        let mut uni_tree = Searcher::new(program).with_eval(super::no_base_prior());
        for (i, r) in fx.all().enumerate() {
            let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
            let o = net_tree.run(&root, &SearchCtx { seed: SEED }, &c, &mut Never);
            if !o.searched || usize::from(o.root_n) <= k {
                continue;
            }
            let rn = usize::from(o.root_n);
            let priors = &o.root_prior[..rn];
            assert!(
                priors.iter().all(|&p| p > 0),
                "root {i}: root_prior not populated: {priors:?}"
            );
            // Expected top-k candidate indices by descending net prior, ties
            // to candidate order.
            let mut order: Vec<usize> = (0..rn).collect();
            order.sort_by(|&a, &b| priors[b].cmp(&priors[a]).then(a.cmp(&b)));
            let want_keys: Vec<_> = order[..k].iter().map(|&idx| o.root_keys[idx]).collect();
            let got_keys: Vec<_> = net_tree
                .tree()
                .edges_of(0)
                .map(|e| net_tree.tree().edge(e).key)
                .collect();
            assert_eq!(
                got_keys, want_keys,
                "root {i} (seed {net_seed}): widened edges did not follow descending net prior (priors={priors:?})"
            );
            if order[..k] != [0, 1] {
                reordered += 1;
            }
            // Uniform widening stays in candidate order and leaves root_prior 0.
            let u = uni_tree.run(&root, &SearchCtx { seed: SEED }, &c, &mut Never);
            assert!(u.root_prior.iter().all(|&p| p == 0));
            let uni_keys: Vec<_> = uni_tree
                .tree()
                .edges_of(0)
                .map(|e| uni_tree.tree().edge(e).key)
                .collect();
            assert_eq!(uni_keys, &u.root_keys[..k]);
            wide_checked += 1;
        }
    }
    assert!(wide_checked > 0, "no root had > {k} candidates");
    assert!(
        reordered > 0,
        "net prior matched candidate order [0, 1] on every root: test did not exercise reordering"
    );
    println!(
        "N2: net-prior widening verified on {wide_checked} root runs ({reordered} reordered vs candidate order)"
    );
}

/// Not a check: the run a Callgrind probe of the prior's cost reads
/// (`--toggle-collect` on `Evaluator::prior`, `GX_SIMD` naming the level):
/// every root searched once with the net prior under the played leaf, and
/// the nodes that read it.
#[test]
#[ignore = "a Callgrind probe, run by hand"]
fn prior_cost_probe() {
    let Some(fx) = roots::build() else {
        return;
    };
    let level = Level::from_env().expect("GX_SIMD names a tier or is unset");
    let o = outcomes(&fx, spec(net(level), false), &cfg(Leaf::Played));
    let priors: u32 = o.iter().map(|o| o.priors + o.prior_refused).sum();
    println!("N2 probe: level {}, {priors} prior reads", level.name());
}

/// (w) With `cand_order = net` the one net `eval` of a wide point orders its
/// candidates and gives its prior: every prior is one `eval` at most, a prior
/// taken from the ordering read costs none, and the key order reads for
/// nothing else, as before.
#[test]
fn a_net_ordered_search_reads_the_net_once_per_prior() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    let level = Level::from_env().expect("GX_SIMD names a tier or is unset");
    for order in [CandOrder::Key, CandOrder::Net] {
        let c = Config {
            cand_order: order,
            ..cfg(Leaf::Played)
        };
        let (mut reads, mut held) = (0, 0);
        for r in fx.all() {
            let mut tree = Searcher::new(program).with_eval(spec(net(level), false));
            let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
            let o = tree.run(&root, &SearchCtx { seed: SEED }, &c, &mut Never);
            let priors = u64::from(o.searched) + u64::from(o.priors + o.prior_refused);
            let want = u64::from(o.net_reads) + priors - u64::from(o.prior_held);
            assert_eq!(tree.evals(), want, "{order:?} {}", r.label);
            if order == CandOrder::Key {
                assert_eq!((o.net_reads, o.prior_held), (0, 0), "{}", r.label);
            }
            (reads, held) = (reads + o.net_reads, held + o.prior_held);
        }
        println!("N2: {order:?}: {reads} reads to order candidates, {held} priors without a read");
    }
}
