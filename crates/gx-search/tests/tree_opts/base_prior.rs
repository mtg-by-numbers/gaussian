//! Base-policy prior (`base_prior_own`, `base_prior_opp`): off is byte-identical
//! (including with `node_cache`), own and opponent nodes read their own key,
//! shares sum to at most `ONE`, and `prior = "net"` ignores both keys.

use gx_infer::mlp::test_net;
use gx_search::eval::{Evaluator, Net, Prior, Spec};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;
use gx_search::tree::node::{ONE, Tree};
use gx_simd::Level;

use super::{SEED, outcome, roots};

fn eval_with(own: u32, opp: u32) -> Evaluator {
    let mut s = Spec::DEFAULT;
    s.set_prior_base(Some(own), Some(opp));
    s.resolve()
}

fn check_node_priors(tree: &Tree, searching: u8, own: u32, opp: u32) -> (u32, u32) {
    let (mut own_n, mut opp_n) = (0u32, 0u32);
    for i in 1..tree.len() {
        let node = tree.node(i);
        if node.leaf() {
            continue;
        }
        let want = if node.seat == searching { own } else { opp };
        let f = node.first_edge;
        let ps: Vec<u32> = (f..f + 6).map(|e| tree.edge(e).prior).filter(|&p| p > 0).collect();
        if want == 0 {
            assert!(ps.is_empty(), "node {i}: unexpected priors {ps:?}");
        } else if !ps.is_empty() {
            assert!(ps.iter().sum::<u32>() <= ONE as u32);
            if node.n_edges == 0 {
                assert_eq!(tree.edge(f).prior, want);
            }
            for &p in &ps {
                assert!(p == want || (1..=5).any(|k| p == (ONE as u32 - want) / k), "{p}");
            }
            if node.seat == searching { own_n += 1 } else { opp_n += 1 }
        }
    }
    (own_n, opp_n)
}

#[test]
fn base_prior_off_is_identical_and_keys_split_own_and_opp() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else { return };
    let prog = fx.program();
    let cfg = Config {
        sims: 24,
        worlds: 4,
        world_seeds: true,
        node_cache: 256,
        stop_early: false,
        ..Config::DEFAULT
    };
    // The default is the share 0.7 at own points (D31); `0` is the earlier search.
    let mut def_t = Searcher::new(prog);
    let mut spelled_t = Searcher::new(prog).with_eval(eval_with(45_875, 0));
    let mut off_t = Searcher::new(prog).with_eval(eval_with(0, 0));
    let mut seen_default = false;
    for r in fx.all() {
        let (a, b) = (outcome(&mut def_t, r, prog, SEED, &cfg), outcome(&mut off_t, r, prog, SEED, &cfg));
        assert_eq!(a, outcome(&mut spelled_t, r, prog, SEED, &cfg));
        assert!(!off_t.tree().has_priors() && b.root_prior == [0; 6]);
        if a.searched {
            assert_eq!(a.root_prior[0], 45_875);
            seen_default = true;
        }
    }
    assert!(seen_default);
    let (own_q, opp_q) = (45_875, 19_661); // 0.7, 0.3
    let mut own_t = Searcher::new(prog).with_eval(eval_with(own_q, 0));
    let mut opp_t = Searcher::new(prog).with_eval(eval_with(0, opp_q));
    let mut both_t = Searcher::new(prog).with_eval(eval_with(own_q, opp_q));
    let (mut roots_n, mut opp_n, mut both_opp) = (0u32, 0u32, 0u32);
    for r in fx.all() {
        let seat = r.dec.answerer;
        let o = outcome(&mut own_t, r, prog, SEED, &cfg);
        if o.searched {
            assert_eq!(o.root_prior[0], own_q);
            assert!(o.root_prior[..usize::from(o.root_n)].iter().sum::<u32>() <= ONE as u32);
            check_node_priors(own_t.tree(), seat, own_q, 0);
            roots_n += 1;
        }
        let p = outcome(&mut opp_t, r, prog, SEED, &cfg);
        if p.searched {
            assert_eq!(p.root_prior, [0; 6]);
            opp_n += check_node_priors(opp_t.tree(), seat, 0, opp_q).1;
        }
        let b = outcome(&mut both_t, r, prog, SEED, &cfg);
        if b.searched {
            assert_eq!(b.root_prior[0], own_q);
            both_opp += check_node_priors(both_t.tree(), seat, own_q, opp_q).1;
        }
    }
    assert!(roots_n > 0 && opp_n > 0 && both_opp > 0);
    let r0 = fx.all().next().expect("a root");
    let one_root = Root::new(&r0.g, &r0.d, prog, r0.dec, &r0.codes[..1]);
    let single = both_t.run(&one_root, &SearchCtx { seed: SEED }, &cfg, &mut Never);
    assert!(!single.searched && single.root_prior == [0; 6] && single.priors == 0);
    let _guard = gx_alloc::check::arm();
    let _ = outcome(&mut both_t, r0, prog, SEED.wrapping_add(1), &cfg);
}

#[test]
fn base_prior_has_no_effect_while_net_prior_is_on() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else { return };
    let prog = fx.program();
    let net = Net::from_bytes(&test_net(7, 4, None), Level::SCALAR).expect("test net");
    let mut s0 = Spec::DEFAULT;
    s0.set_net(Some(net));
    s0.set_prior(Prior::Net);
    let mut s1 = s0;
    s1.set_prior_base(Some(45_875), Some(45_875));
    let (mut t0, mut t1) = (Searcher::new(prog).with_eval(s0.resolve()), Searcher::new(prog).with_eval(s1.resolve()));
    let cfg = Config { sims: 16, ..Config::DEFAULT };
    for r in fx.all().take(4) {
        assert_eq!(outcome(&mut t0, r, prog, SEED, &cfg), outcome(&mut t1, r, prog, SEED, &cfg));
    }
}
