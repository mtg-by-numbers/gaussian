//! `judge::reduce`: `regret reduce`'s table (regret R1b): the recorded
//! choices' regret by arm and decision class, with 95% seed-block intervals.
//!
//! Design: module map row `gx-run` in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! A row's arm is the listed arm at the answering seat; its group is a part
//! of its class tuple ([`By`]). Each regret is first averaged over a seed's
//! points of the arm and group, the block `pair` and the census score by,
//! then over the seeds by [`stats::estimate`] (its t interval). Only the
//! cross-fitted and the relative regret compare anything; the raw one is
//! printed as the winner's curse's size.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::doc::{Doc, class_name};
use super::walk::Row;
use crate::pair::stats::{self, Estimate};

/// What a table row groups by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Every point of an arm together.
    All,
    /// The decision kind (`priority`, `target`, `attack`, `block`).
    Kind,
    /// The recorded choice's action class.
    Pick,
    /// The judge's best candidate's action class.
    Best,
    /// The whole class tuple, kind.whose.step.stack.
    Key,
}

impl By {
    /// `all`, `kind`, `pick`, `best` or `key`.
    pub fn of(s: &str) -> Option<By> {
        Some(match s {
            "all" => By::All,
            "kind" => By::Kind,
            "pick" => By::Pick,
            "best" => By::Best,
            "key" => By::Key,
            _ => return None,
        })
    }
}

/// The candidate the judge rates best, the first on a tie.
pub fn best(r: &Row) -> Option<usize> {
    let mut at: Option<(usize, f64)> = None;
    for (i, c) in r.cands.iter().enumerate() {
        if let Some(v) = c.v
            && at.is_none_or(|(_, b)| v > b)
        {
            at = Some((i, v));
        }
    }
    at.map(|(i, _)| i)
}

/// `r`'s group under `by`.
pub fn group(r: &Row, by: By) -> String {
    let class = |i: Option<usize>| {
        i.and_then(|i| r.cands.get(i))
            .map_or("none", |c| class_name(c.class))
    };
    match by {
        By::All => "all".to_owned(),
        By::Kind => r.class.split('.').next().unwrap_or("").to_owned(),
        By::Pick => class(Some(0)).to_owned(),
        By::Best => class(best(r)).to_owned(),
        By::Key => r.class.clone(),
    }
}

/// One cell's sums: per seed, each measure's sum and count.
#[derive(Default)]
struct Cell {
    points: u64,
    seeds: BTreeMap<u64, [(f64, u32); 4]>,
}

impl Cell {
    fn add(&mut self, r: &Row) {
        self.points += 1;
        let g = r.regret;
        let flip = best(r).map(|b| if b == 0 { 0.0 } else { 1.0 });
        let vals = [
            g.map(|g| g.raw),
            g.and_then(|g| g.cross),
            g.and_then(|g| g.relative),
            flip,
        ];
        let s = self.seeds.entry(r.seed).or_default();
        for (acc, v) in s.iter_mut().zip(vals) {
            if let Some(v) = v {
                acc.0 += v;
                acc.1 += 1;
            }
        }
    }

    fn estimate(&self, m: usize) -> Estimate {
        let blocks: Vec<f64> = self
            .seeds
            .values()
            .filter(|s| s[m].1 > 0)
            .map(|s| s[m].0 / f64::from(s[m].1))
            .collect();
        stats::estimate(&blocks, 0.0)
    }
}

fn show(e: &Estimate) -> String {
    match (e.mean, e.t_lo, e.t_hi) {
        (None, ..) => "n/a".to_owned(),
        (Some(m), Some(lo), Some(hi)) => format!("{m:.4} [{lo:.4}, {hi:.4}]"),
        (Some(m), ..) => format!("{m:.4} ({})", e.n),
    }
}

/// The table over `docs`: a line per arm and group, in label then group
/// order.
pub fn table(docs: &[Doc], by: By) -> String {
    let mut cells: BTreeMap<(String, String), Cell> = BTreeMap::new();
    for d in docs {
        for r in &d.rows {
            let arm = d.arms.get(usize::from(r.arm)).cloned().unwrap_or_default();
            cells.entry((arm, group(r, by))).or_default().add(r);
        }
    }
    let mut out = String::from(
        "| arm | group | points | seeds | raw | cross-fitted | relative | best is not the pick |\n\
         |---|---|---:|---:|---|---|---|---|",
    );
    for ((arm, g), c) in &cells {
        let _ = write!(
            out,
            "\n| {arm} | {g} | {} | {} | {} | {} | {} | {} |",
            c.points,
            c.seeds.len(),
            show(&c.estimate(0)),
            show(&c.estimate(1)),
            show(&c.estimate(2)),
            show(&c.estimate(3)),
        );
    }
    out.push_str(
        "\n\nRegret is in the answering seat's win share: the best candidate's (or the \
         reference's) mean less the recorded choice's, averaged per seed, then over the seeds \
         (95% t interval). Raw is biased upward (the best of noisy means); compare the \
         cross-fitted and relative columns only.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::judge::Regret;
    use crate::judge::walk::Cand;

    /// A two-candidate point of seed `seed`: the pick (a pass) is worth
    /// `pick`, a cast `other`.
    fn point(seed: u64, arm: u8, pick: f64, other: f64) -> Row {
        let c = |index, class, v| Cand {
            index,
            class,
            v: Some(v),
            even: Some(v),
            odd: Some(v),
            sig: None,
        };
        Row {
            seed,
            rotation: 0,
            arm,
            seat: 0,
            k: 1,
            turn: 1,
            class: "priority.own.main1.empty".to_owned(),
            worlds: 2,
            reference: None,
            proposals: Vec::new(),
            regret: Some(Regret {
                raw: (other - pick).max(0.0),
                cross: Some((other - pick).max(0.0)),
                relative: None,
            }),
            cands: vec![c(0, 0x00, pick), c(1, 0x30, other)],
        }
    }

    #[test]
    fn a_cell_averages_within_a_seed_then_over_the_seeds() {
        let d = Doc {
            arms: vec!["a".to_owned(), "b".to_owned()],
            rows: vec![
                point(1, 0, 0.5, 0.75),
                point(1, 0, 0.5, 0.25),
                point(2, 0, 0.25, 0.5),
                point(1, 1, 0.5, 0.5),
            ],
            ..Doc::default()
        };
        let t = table(&[d], By::Pick);
        // Arm a: seed 1 averages 0.25 and 0 to 0.125, seed 2 is 0.25.
        assert!(t.contains("| a | pass | 3 | 2 | 0.1875 ["), "{t}");
        assert!(t.contains("| b | pass | 1 | 1 | 0.0000 (1) |"), "{t}");
        assert!(t.contains("| n/a |"), "no reference: {t}");
        let best = table(&[Doc { ..Doc::default() }], By::Best);
        assert!(!best.contains("| a |"));
        assert_eq!(By::of("key"), Some(By::Key));
        assert_eq!(By::of("seat"), None);
    }
}
