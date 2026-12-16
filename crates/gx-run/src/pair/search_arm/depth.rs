//! The depth part of the tree's cost row (evalmix C08), per arm: how deep the
//! scored simulations' leaves were in searched points and in game decisions
//! from the root (median and 90th percentile), and the share that reached the
//! searching seat's next turn.
//!
//! Each seat tallies its own searches' [`tree::Outcome`] histograms, and an arm
//! adds its tally to the run's, under its name, when it is dropped at the end
//! of its game: arms of one name (the field's three seats) share a line, so a
//! candidate and a field that both search are read apart. Report-only: nothing
//! here feeds an answer, and no clock is read.

use std::sync::Mutex;

use gx_search::tree::{self, DECISION_BINS, POINT_BINS};

use super::SearchArm;

/// One seat's (or one arm name's) summed histograms.
#[derive(Clone)]
pub(super) struct Tally {
    points: [u64; POINT_BINS],
    decisions: [u64; DECISION_BINS],
    next_turn: u64,
    scored: u64,
}

impl Tally {
    pub(super) const ZERO: Tally = Tally {
        points: [0; POINT_BINS],
        decisions: [0; DECISION_BINS],
        next_turn: 0,
        scored: 0,
    };

    /// Adds one search's leaves.
    pub(super) fn add(&mut self, o: &tree::Outcome) {
        for (t, &n) in self.points.iter_mut().zip(&o.leaf_points) {
            *t += u64::from(n);
        }
        for (t, &n) in self.decisions.iter_mut().zip(&o.leaf_decisions) {
            *t += u64::from(n);
        }
        self.next_turn += u64::from(o.next_turn);
        self.scored += u64::from(o.scored);
    }

    fn merge(&mut self, o: &Tally) {
        for (t, n) in self.points.iter_mut().zip(&o.points) {
            *t += n;
        }
        for (t, n) in self.decisions.iter_mut().zip(&o.decisions) {
            *t += n;
        }
        self.next_turn += o.next_turn;
        self.scored += o.scored;
    }
}

/// The run's tallies by arm name, in the order the arms first finished a game.
static RUN: Mutex<Vec<(String, Tally)>> = Mutex::new(Vec::new());

impl Drop for SearchArm<'_> {
    fn drop(&mut self) {
        self.reclaim();
        super::qgap::merge(&self.name, &self.st.qgap);
        super::reuse::merge(&self.name, &self.st.reuse);
        let t = &self.st.depth;
        if t.scored == 0 {
            return;
        }
        let mut run = RUN.lock().unwrap_or_else(|e| e.into_inner());
        match run.iter_mut().find(|(n, _)| *n == self.name) {
            Some((_, sum)) => sum.merge(t),
            None => run.push((self.name.clone(), t.clone())),
        }
    }
}

/// The bin holding the `pct`th percentile (nearest rank) of `hist`, written
/// with a `+` when it is the last bin (every value from it up).
fn percentile(hist: &[u64], pct: u64) -> String {
    let total: u64 = hist.iter().sum();
    let rank = (total * pct).div_ceil(100).max(1);
    let mut seen = 0;
    for (b, &n) in hist.iter().enumerate() {
        seen += n;
        if seen >= rank {
            return if b + 1 == hist.len() {
                format!("{b}+")
            } else {
                b.to_string()
            };
        }
    }
    "none".to_owned()
}

/// One arm's part of the row.
fn line(name: &str, t: &Tally) -> String {
    format!(
        " {name}: leaf depth {} median, {} 90th searched points; {} median, {} 90th decisions \
         from the root; {:.1}% of {} scored simulations reach the seat's next turn",
        percentile(&t.points, 50),
        percentile(&t.points, 90),
        percentile(&t.decisions, 50),
        percentile(&t.decisions, 90),
        100.0 * t.next_turn as f64 / t.scored.max(1) as f64,
        t.scored,
    )
}

/// The depth part of the cost row, for every arm that scored a simulation.
pub(super) fn row() -> String {
    let run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    if run.is_empty() {
        return String::new();
    }
    let arms: Vec<String> = run.iter().map(|(n, t)| line(n, t)).collect();
    format!("; depth per arm:{}", arms.join(";"))
}

#[cfg(test)]
mod tests {
    use super::{Tally, line, percentile};

    #[test]
    fn a_percentile_is_the_nearest_rank_bin() {
        assert_eq!(percentile(&[0, 2, 1, 1, 0], 50), "1");
        assert_eq!(percentile(&[0, 2, 1, 1, 0], 90), "3");
        assert_eq!(percentile(&[0, 0, 0, 5], 50), "3+");
        assert_eq!(percentile(&[0, 0, 0], 50), "none");
    }

    #[test]
    fn a_line_reads_one_tally() {
        let mut t = Tally::ZERO;
        t.points[2] = 3;
        t.points[5] = 1;
        t.decisions[10] = 4;
        t.next_turn = 1;
        t.scored = 4;
        assert_eq!(
            line("search-tree-25", &t),
            " search-tree-25: leaf depth 2 median, 5 90th searched points; 10 median, 10 90th \
             decisions from the root; 25.0% of 4 scored simulations reach the seat's next turn"
        );
    }
}
