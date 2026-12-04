//! (m) diverged simulations: a sibling child instead of a value the edge never
//! sees (`Config::diverge_siblings`, on by default).
//!
//! An edge's Q used to be its single child's mean, so a simulation whose world
//! reached a different `(seat, kind)` than that child counted a visit the
//! edge's value never took (`diverged`). With the rule on, the reached point
//! gets its own child beside the first (`Node::next`), and the edge's Q is the
//! visit-weighted mean over its children: every edge visit now reaches a
//! child. With the rule off the lost visits are exactly the diverged count,
//! main's behaviour.

use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::Searcher;
use gx_search::tree::key::EdgeKey;
use gx_search::tree::node::{NONE, Tree};

use super::{SEED, outcome, roots};

/// The summed visits of edge `e`'s children.
fn child_visits(t: &Tree, e: u32) -> u64 {
    t.children(e).map(|c| u64::from(t.node(c).visits)).sum()
}

/// Every edge visit reaches a child: at `Config::DEFAULT` and 400
/// simulations, each edge with `n > 0` has children whose visits sum to `n`.
#[test]
fn every_edge_visit_reaches_a_child() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 400,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let (mut edges, mut sibling_sims) = (0u64, 0u64);
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        assert!(
            o.siblings <= o.diverged,
            "root {i} ({}): {} siblings of {} diverged: {o:?}",
            r.label,
            o.siblings,
            o.diverged
        );
        sibling_sims += u64::from(o.siblings);
        let t = s.tree();
        for node in 0..t.len() {
            for e in t.edges_of(node) {
                let edge = t.edge(e);
                if edge.n == 0 {
                    continue;
                }
                assert_eq!(
                    u64::from(edge.n),
                    child_visits(t, e),
                    "root {i} ({}), node {node}, edge {e}: {} visits, its children see {}",
                    r.label,
                    edge.n,
                    child_visits(t, e)
                );
                edges += 1;
            }
        }
    }
    assert!(edges > 0, "no edge was visited");
    assert!(
        sibling_sims > 0,
        "no world diverged: the test proves nothing"
    );
    eprintln!("tree: (m) {edges} visited edges reach a child, {sibling_sims} sibling children");
}

/// One child gives the child's mean; a sibling makes Q their visit-weighted
/// mean, and `child_for` finds each.
#[test]
fn one_child_q_is_unchanged() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let mut t = Tree::new();
    t.reserve(8);
    let root = t.add(0, 0, NONE, NONE).unwrap();
    let mut av = [0u32; MAX_CANDIDATES];
    let (n, _) = t.visit(root, [EdgeKey(7)].into_iter(), MAX_CANDIDATES, &mut av);
    assert_eq!(n, 1, "one edge");
    let e = av[0];
    let c1 = t.add(1, 0, root, e).unwrap();
    t.backup(c1, &[10, 20, 30, 40]);
    assert_eq!(t.edge(e).child, c1);
    assert_eq!(t.children(e).collect::<Vec<_>>(), vec![c1]);
    assert_eq!(t.q(root, e), 10, "one child: its mean for the node's seat");
    let c2 = t.add(2, 1, root, e).unwrap();
    assert_eq!(
        t.edge(e).child,
        c1,
        "a sibling never replaces the first child"
    );
    assert_eq!(t.node(c1).next, c2, "the sibling is appended to the chain");
    t.backup(c2, &[40, 30, 20, 10]);
    t.backup(c2, &[40, 30, 20, 10]);
    assert_eq!(t.q(root, e), 30, "(10 * 1 + 40 * 2) / 3");
    assert_eq!(t.children(e).collect::<Vec<_>>(), vec![c1, c2]);
    assert_eq!(t.child_for(e, 1, 0), Some(c1));
    assert_eq!(t.child_for(e, 2, 1), Some(c2));
    assert_eq!(t.child_for(e, 3, 0), None);
}

/// With the rule off, today's rule holds: no sibling is added, and the visits
/// an edge counted without a child backup are exactly its diverged
/// simulations.
#[test]
fn siblings_off_is_today() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        diverge_siblings: false,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let mut diverged = 0u64;
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        assert_eq!(
            o.siblings, 0,
            "root {i} ({}): a sibling with the rule off: {o:?}",
            r.label
        );
        let t = s.tree();
        let mut lost = 0u64;
        for node in 0..t.len() {
            for e in t.edges_of(node) {
                let edge = t.edge(e);
                if edge.child == NONE {
                    continue;
                }
                let have = child_visits(t, e);
                if u64::from(edge.n) > have {
                    lost += u64::from(edge.n) - have;
                }
            }
        }
        assert_eq!(
            lost,
            u64::from(o.diverged),
            "root {i} ({}): edge visits without a child backup are not the diverged count: {o:?}",
            r.label
        );
        diverged += u64::from(o.diverged);
    }
    assert!(
        diverged > 0,
        "no simulation diverged: the test proves nothing"
    );
    eprintln!("tree: (m) rule off: {diverged} diverged simulations, no sibling child");
}
