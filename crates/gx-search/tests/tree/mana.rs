//! A priority mana ability is never a searched candidate (D1 (b)): the base
//! policy pays mana, and activating one keeps priority, so an edge for it
//! spends the simulation without ever reaching the opponents' actions.

use gx_core::legal::{class, class_of};

use super::{GATE, outcome, roots};
use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::Searcher;
use gx_search::tree::key::{Cands, candidates};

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
