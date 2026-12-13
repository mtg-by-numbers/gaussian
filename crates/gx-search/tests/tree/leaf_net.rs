//! (v) A net's heads as evaluator signals (N1, `gx_search::eval::net`): the
//! seeded `mlp/1` test net's `value` head read through the searching seat's
//! `SeatView`, encoded by the net's own `rows/2`.
//!
//! - Listed at weight 0 beside the seven default signals it changes
//!   nothing: every seat's value at every fixture root equals the default
//!   evaluator's, and a tree and a flat search under it give the `Outcome`
//!   of the default search, while the net runs at every leaf; a second tree
//!   run allocates nothing.
//! - At a weight it is read: the search runs on the real roots, the same
//!   twice, the same at every `gx_simd::Level` the host has, and moves the
//!   outcome at some root.

use gx_alloc::check;
use gx_infer::mlp::test_net;
use gx_search::eval::{Evaluator, Net, Spec};
use gx_search::sim::leaf::Leaf;
use gx_search::sim::{Config, Never, Root, SEATS, SearchCtx, flat};
use gx_search::tree::{Outcome, Searcher};
use gx_simd::Level;
use gx_state::play::scratch::Scratch;

use super::{SEED, perm, roots};

const SIMS: u32 = 32;

/// The net's weight when it is read: a whole pot worth 64 material points
/// (`eval::NET_UNIT`), M1's comparable scale.
const W: i16 = 64;

/// The seven default signals and the test net's `value`, weighed `w`.
fn spec(net: Net, w: i16) -> Evaluator {
    let mut s = Spec::DEFAULT;
    s.set_net(Some(net));
    let names = [
        "life",
        "hand",
        "permanents",
        "stats",
        "commander",
        "stack",
        "mana",
    ];
    let mut list = names.to_vec();
    list.push("net:value");
    s.set_signal_names(&list).expect("signals");
    s.set_weights(&[1, 2, 3, 1, -2, 0, 3, w]).expect("weights");
    s.check().expect("one weight each");
    s.check_net().expect("a per-seat head of the net");
    s.resolve()
}

fn net(level: Level) -> Net {
    Net::from_bytes(&test_net(7, 4, None), level).expect("the test net loads")
}

/// (v) At weight 0 the net changes no value and no search.
#[test]
fn a_net_at_weight_zero_is_the_default() {
    let _g = super::GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    // The process's level, as a driver loads it (`GX_SIMD` caps it).
    let level = Level::from_env().expect("GX_SIMD names a tier or is unset");
    let mut zero = spec(net(level), 0);
    let mut def = Evaluator::default();
    assert_ne!(zero.hash(), def.hash());
    for r in fx.all() {
        for seat in 0..SEATS as u8 {
            let (mut g1, mut d1) = (Box::new(*r.g), Box::new(*r.d));
            let (mut g2, mut d2) = (Box::new(*r.g), Box::new(*r.d));
            let mut x = Box::new(Scratch::ZERO);
            let want = def.value(&mut g1, &mut d1, program, &mut x, seat);
            let got = zero.value(&mut g2, &mut d2, program, &mut x, seat);
            assert_eq!(got, want, "{}: seat {seat}", r.label);
        }
    }
    let played = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    let mix = Config {
        leaf: Leaf::Mix,
        ..played
    };
    let mut tree = Searcher::new(program).with_eval(zero.clone());
    let mut base = Searcher::new(program);
    let mut fl = flat::Searcher::new(program).with_eval(zero);
    let mut fl_base = flat::Searcher::new(program);
    let d = perm::fresh();
    let mut runs = 0;
    for (i, r) in fx.all().enumerate() {
        let root = Root::new(&r.g, &d, program, r.dec, &r.codes);
        let cx = SearchCtx { seed: SEED };
        let at = format!("root {i} ({})", r.label);
        let want = base.run(&root, &cx, &played, &mut Never);
        tree.run(&root, &cx, &mix, &mut Never);
        let armed = check::arm();
        let got = tree.run(&root, &cx, &mix, &mut Never);
        assert_eq!(armed.disarm(), 0, "{at}: a net run allocated");
        assert_eq!(got, want, "{at}: tree");
        let f = fl.run(&root, &cx, &mix, &mut Never);
        assert_eq!(
            f,
            fl_base.run(&root, &cx, &played, &mut Never),
            "{at}: flat"
        );
        runs += 1;
    }
    println!("N1: {runs} roots, net:value at weight 0 = the default, tree and flat");
}

/// Every root's tree outcome with the net weighed `w` at `level`.
fn outcomes(fx: &roots::Fixture, level: Level, w: i16) -> Vec<Outcome> {
    let program = fx.program();
    let cfg = Config {
        sims: SIMS,
        leaf: Leaf::Mix,
        ..Config::DEFAULT
    };
    let mut tree = Searcher::new(program).with_eval(spec(net(level), w));
    fx.all()
        .map(|r| {
            let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
            tree.run(&root, &SearchCtx { seed: SEED }, &cfg, &mut Never)
        })
        .collect()
}

/// (v) At a weight the net is read: the same outcomes twice and at every
/// level, and not the weight-0 outcomes everywhere.
#[test]
fn a_net_at_a_weight_is_the_same_at_every_level() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let zero = outcomes(&fx, Level::SCALAR, 0);
    let want = outcomes(&fx, Level::SCALAR, W);
    assert_eq!(outcomes(&fx, Level::SCALAR, W), want, "twice");
    for level in Level::detect().available() {
        assert_eq!(outcomes(&fx, level, W), want, "{}", level.name());
        println!("N1: level {} = scalar", level.name());
    }
    let moved = want.iter().zip(&zero).filter(|(a, b)| a != b).count();
    assert!(moved > 0, "the net moved no outcome");
    println!(
        "N1: net:value at weight {W} moved {moved} of {} roots",
        want.len()
    );
}

/// (v) Across weights 0, 16, 32, 64, 128, `net:value` shifts leaf shares
/// smoothly and monotonically in the direction of the net's preference.
#[test]
fn net_value_shifts_leaf_shares_monotonically_across_weights() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let program = fx.program();
    let n = net(Level::SCALAR);
    let weights = [0i16, 16, 32, 64, 128];
    let mut evals: Vec<Evaluator> = weights.iter().map(|&w| spec(n, w)).collect();
    let mut shifted_at_16 = 0usize;
    let mut strictly_moved = 0usize;
    for r in fx.all() {
        let seat = r.dec.answerer;
        let mut vals = Vec::with_capacity(weights.len());
        for ev in &mut evals {
            let (mut g, mut d) = (Box::new(*r.g), Box::new(*r.d));
            let mut x = Box::new(Scratch::ZERO);
            vals.push(ev.value(&mut g, &mut d, program, &mut x, seat));
        }
        // Identify the seat the net boosted most vs least at w = 128 relative
        // to w = 0.
        let mut best = 0usize;
        let mut worst = 0usize;
        for s in 1..SEATS {
            if vals[4][s] - vals[0][s] > vals[4][best] - vals[0][best] {
                best = s;
            }
            if vals[4][s] - vals[0][s] < vals[4][worst] - vals[0][worst] {
                worst = s;
            }
        }
        let gaps: Vec<i64> = vals.iter().map(|v| v[best] - v[worst]).collect();
        for pair in gaps.windows(2) {
            assert!(
                pair[1] >= pair[0],
                "{}: gap fell across weights: {gaps:?}",
                r.label
            );
        }
        if vals[1] != vals[0] {
            shifted_at_16 += 1;
        }
        if gaps[4] > gaps[0] {
            strictly_moved += 1;
        }
    }
    assert!(shifted_at_16 > 0, "w = 16 moved no root's leaf shares");
    assert!(
        strictly_moved > 0,
        "w = 128 did not widen best-vs-worst gap"
    );
    println!("N1: monotonic across w=0..128; {shifted_at_16} roots shifted already at w=16");
}
