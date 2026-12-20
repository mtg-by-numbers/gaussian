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
//! run and kept, as a `pair` seat keeps its own across a game. The searcher,
//! the grammar and the placing are `gx_run::judge`'s (search proposes,
//! playouts score); this file keeps the screen's own measures.
//!
//! The choice is an index into the legal list, which need not be one of the
//! screen's candidates (the tree keys its candidates, the screen orders codes);
//! such a choice is played out too, as an extra edge under the same worlds,
//! and never enters a leaf arm's row.

use std::fmt::Write as _;

use gx_core::control::Decision;
use gx_run::judge;
use gx_run::pair::game::{Live, Tables};

use crate::metrics::{self, Mean};

pub use gx_run::judge::place;

/// One search arm to screen.
pub type Spec = judge::Search;

/// A `search-` arm name as `pair` reads it; anything else is refused.
pub fn spec(text: &str) -> Result<Spec, String> {
    judge::Search::of(text).map_err(|e| format!("--search {text}: {e}"))
}

/// A search arm with its searcher and what it summed.
pub struct Searcher<'p> {
    pub spec: Spec,
    judge: judge::Searcher<'p>,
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
    /// `spec`'s searcher over `t`'s program.
    pub fn new(spec: &Spec, t: &'p Tables) -> Self {
        Searcher {
            spec: spec.clone(),
            judge: judge::Searcher::new(spec, t),
            sums: Picked::default(),
        }
    }

    /// The arm's choice at `live`'s posed decision over `codes`, for game
    /// seed `seed` ([`Live::seed`]), `prev` the decision answered just before it.
    pub fn choose(
        &mut self,
        t: &Tables,
        seed: u64,
        live: &Live,
        prev: Option<&Decision>,
        codes: &[u32],
    ) -> u16 {
        self.judge.choose(t, seed, live, prev, codes)
    }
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
