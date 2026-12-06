//! `--search ARM`: a search arm asked at each sibling point, scored against
//! the playouts beside the leaf arms (evalmix C05).
//!
//! An arm is a `pair` search arm name (`search-tree-25`, `search-tree-100`,
//! `search-flat-8`, any suffix `pair` reads), parsed by `pair`'s own grammar,
//! so the two examples cannot disagree about what a name means. At a sibling
//! point the arm's searcher runs from the live position for the answering
//! seat, with the decision seed the seat would be asked with in `pair`
//! (`gx_policy::seed::decision_seed`) and the decision answered just before it;
//! its choice is the root's `Outcome.choice` (the cast of a payment plan, the
//! first decision of a declaration's variant). The searcher is built once a
//! run and kept, as a `pair` seat keeps its own across a game.
//!
//! The choice is an index into the legal list, which need not be one of the
//! screen's candidates (the tree keys its candidates, the screen orders codes);
//! such a choice is played out too, as an extra edge under the same worlds,
//! and never enters a leaf arm's row.

use std::fmt::Write as _;

use gx_core::control::Decision;
use gx_policy::seed::decision_seed;
use gx_policy::{Hbot, WithFacts};
use gx_run::pair::game::{Live, Tables};
use gx_run::pair::search_arm::{self, Kind, Walk};
use gx_search::sim::{Config, Never, Root, SearchCtx, flat};
use gx_search::tree;

use crate::metrics::{self, Mean};

/// Positions a `-tt` arm's table holds, as `pair` reserves them.
const TT_ENTRIES: u32 = 4096;

/// One search arm to screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub name: String,
    kind: Kind,
    cfg: Config,
    walk: Walk,
}

/// A `search-` arm name as `pair` reads it; anything else is refused.
pub fn spec(text: &str) -> Result<Spec, String> {
    match search_arm::spec(text) {
        Some(Ok((kind, cfg, walk))) => Ok(Spec {
            name: text.to_owned(),
            kind,
            cfg,
            walk,
        }),
        Some(Err(e)) => Err(format!("--search {text}: {e}")),
        None => Err(format!(
            "--search {text}: a search arm ({})",
            search_arm::FORMS
        )),
    }
}

/// The searcher an arm holds, as `pair`'s search arm builds it.
enum Engine<'p> {
    Flat(flat::Searcher<'p>),
    Tree(tree::Searcher<'p>),
    TreeHbot(Box<tree::Searcher<'p, WithFacts<'p, Hbot>>>),
}

/// A search arm with its searcher and what it summed.
pub struct Searcher<'p> {
    pub spec: Spec,
    engine: Engine<'p>,
    pub sums: Picked,
}

/// A search arm's measures over a run's sibling rows.
#[derive(Clone, Debug, Default)]
pub struct Picked {
    top1: Mean,
    regret: Mean,
    outside: u64,
    unscored: u64,
}

impl Picked {
    /// One row: the candidates' truths and the chosen edge's truth (`None`
    /// when no playout of it finished), `outside` the candidates or not.
    pub fn add(&mut self, truth: &[f64], v: Option<f64>, outside: bool) {
        self.outside += u64::from(outside);
        match v.and_then(|v| metrics::pick(truth, v)) {
            Some((top, regret)) => {
                self.top1.add(if top { 1.0 } else { 0.0 });
                self.regret.add(regret);
            }
            None => self.unscored += 1,
        }
    }

    /// The summary line's measures.
    pub fn line(&self) -> String {
        let show = |m: &Mean| {
            m.get()
                .map_or_else(|| "none".to_owned(), |x| format!("{x:.4}"))
        };
        format!(
            "{} points, top-1 {}, regret {}; {} chosen outside the candidates, {} unscored",
            self.top1.count(),
            show(&self.top1),
            show(&self.regret),
            self.outside,
            self.unscored
        )
    }
}

impl<'p> Searcher<'p> {
    /// `spec`'s searcher over `t`'s program, its walk's facts attached.
    pub fn new(spec: &Spec, t: &'p Tables) -> Self {
        let engine = match (spec.kind, spec.walk) {
            (Kind::Flat, _) => Engine::Flat(flat::Searcher::new(&t.book)),
            (Kind::Tree, Walk::Heuristic) => {
                let mut s = tree::Searcher::new(&t.book);
                if spec.cfg.tt {
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::Tree(s)
            }
            (Kind::Tree, Walk::Hbot) => {
                let pol = WithFacts::new(Hbot::new(), &t.facts);
                let mut s = tree::Searcher::with_policy(&t.book, pol);
                if spec.cfg.tt {
                    s.tt_reserve(TT_ENTRIES);
                }
                Engine::TreeHbot(Box::new(s))
            }
        };
        Searcher {
            spec: spec.clone(),
            engine,
            sums: Picked::default(),
        }
    }

    /// The arm's choice at `live`'s posed decision over `codes`, for game
    /// `seed`, `prev` the decision answered just before it.
    pub fn choose(
        &mut self,
        t: &Tables,
        seed: u64,
        live: &Live,
        prev: Option<&Decision>,
        codes: &[u32],
    ) -> u16 {
        let seat = live.dec.answerer;
        let ordinal = live.ordinal.get(usize::from(seat)).copied().unwrap_or(0);
        let cx = SearchCtx {
            seed: decision_seed(seed, seat, u64::from(ordinal)),
        };
        let root = Root::new(&live.g, &live.d, &t.book, live.dec, codes);
        let cfg = &self.spec.cfg;
        match &mut self.engine {
            Engine::Flat(s) => s.run(&root, &cx, cfg, &mut Never).choice,
            Engine::Tree(s) => s.run(&root.after(prev), &cx, cfg, &mut Never).choice,
            Engine::TreeHbot(s) => s.run(&root.after(prev), &cx, cfg, &mut Never).choice,
        }
    }
}

/// Where each choice sits among a point's candidates: its position there, or
/// a new edge after them (`extra` lists those edges' indices, each once).
pub fn place(cands: &[u16], choices: &[u16]) -> (Vec<usize>, Vec<u16>) {
    let mut extra: Vec<u16> = Vec::new();
    let at = choices
        .iter()
        .map(|&i| match cands.iter().position(|&c| c == i) {
            Some(k) => k,
            None => {
                let k = extra.iter().position(|&e| e == i).unwrap_or_else(|| {
                    extra.push(i);
                    extra.len() - 1
                });
                cands.len() + k
            }
        })
        .collect();
    (at, extra)
}

/// The summary row's fields for the C05 flags, each only when it is given
/// (`--playout-policy`, `--search`): with neither the row is what it was.
pub fn summary(playout: Option<&str>, arms: &[Spec]) -> String {
    let mut out = String::new();
    if let Some(p) = playout {
        let _ = write!(out, ",\"playout_policy\":\"{p}\"");
    }
    if !arms.is_empty() {
        let names: Vec<String> = arms.iter().map(|s| format!("\"{}\"", s.name)).collect();
        let _ = write!(out, ",\"search\":[{}]", names.join(","));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_search::sim::Settle;

    fn args(extra: &[&str]) -> Result<crate::Args, String> {
        let base = ["--seeds", "1..2", "--arms", "played", "--commit", "x"];
        let v: Vec<String> = base.iter().chain(extra).map(|s| (*s).to_owned()).collect();
        crate::parse(&v)
    }

    #[test]
    fn the_playouts_play_the_policy_and_nothing_is_searched_by_default() {
        let a = args(&[]).unwrap();
        assert_eq!((a.playout(), a.search.len()), ("hbot", 0));
        // Neither flag: the summary row gains nothing.
        assert_eq!(summary(a.playout_policy.as_deref(), &a.search), "");
        assert_eq!(
            args(&["--policy", "heuristic"]).unwrap().playout(),
            "heuristic"
        );
        let a = args(&[
            "--playout-policy",
            "heuristic",
            "--search",
            "search-tree-25,search-tree-100",
        ])
        .unwrap();
        assert_eq!((a.policy.as_str(), a.playout()), ("hbot", "heuristic"));
        let names: Vec<&str> = a.search.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["search-tree-25", "search-tree-100"]);
        assert_eq!(
            summary(a.playout_policy.as_deref(), &a.search),
            r#","playout_policy":"heuristic","search":["search-tree-25","search-tree-100"]"#
        );
        for bad in [
            &["--search", "played"][..],
            &["--search", "search-tree-25,"],
            &["--search", "hbot"],
            &["--playout-policy"],
        ] {
            assert!(args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_search_arm_is_read_by_pairs_grammar() {
        let s = spec("search-tree-25").unwrap();
        assert_eq!((s.kind, s.walk), (Kind::Tree, Walk::Hbot));
        assert_eq!(s.cfg.sims, 25);
        assert_eq!(s.cfg.leaf_settle, Settle::Stack);
        let s = spec("search-tree-100-heuristic").unwrap();
        assert_eq!(
            (s.kind, s.walk, s.cfg.sims),
            (Kind::Tree, Walk::Heuristic, 100)
        );
        assert_eq!(spec("search-flat").unwrap().kind, Kind::Flat);
        for bad in ["", "hbot", "played", "search-tree-25-bogus", "search-"] {
            assert!(spec(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_choice_outside_the_candidates_is_an_extra_edge_once() {
        let cands = [4u16, 0, 2];
        let (at, extra) = place(&cands, &[2, 7, 4, 7, 9]);
        assert_eq!(at, vec![2, 3, 0, 3, 4]);
        assert_eq!(extra, vec![7, 9]);
        assert_eq!(place(&cands, &[]), (vec![], vec![]));
    }

    #[test]
    fn a_pick_is_scored_against_the_candidates_best() {
        let mut p = Picked::default();
        p.add(&[0.5, 0.25, 0.75], Some(0.75), false);
        p.add(&[0.5, 0.25, 0.75], Some(0.25), false);
        // Outside the candidates and better than all of them: no regret.
        p.add(&[0.5, 0.25], Some(0.625), true);
        p.add(&[0.5, 0.25], None, true);
        assert_eq!((p.top1.count(), p.outside, p.unscored), (3, 2, 1));
        assert!((p.top1.get().unwrap() - 2.0 / 3.0).abs() < 1e-12);
        assert!((p.regret.get().unwrap() - 0.375 / 3.0).abs() < 1e-12);
        assert!(
            p.line()
                .starts_with("3 points, top-1 0.6667, regret 0.1250; 2 chosen")
        );
    }
}
