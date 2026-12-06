//! `pair --report qgap` (regret R0): per arm, how far the tree's choice sat
//! from its own best root value. For each searched root that chose by visits
//! (not stopped), over the candidates the run visited:
//!
//! - the **Q-gap**, the best candidate's `root_q` less the chosen one's;
//! - the chosen edge's **visit share** of the root's visits;
//! - the **Q span**, the largest `root_q` less the smallest.
//!
//! All in the searching seat's win share (Q16 of the pot over
//! [`ONE`]). The choice is the most-visited edge, so a gap is non-zero only
//! where the visits and the Q order disagree; the same samples choose and
//! score, so the gap is biased, and it is read as confidence, never as a
//! gate. Each seat tallies its own searches and an arm adds its tally to the
//! run's under its name when it is dropped, as [`super::depth`] does.
//! Report-only: nothing here feeds an answer, and no clock is read.

use std::sync::Mutex;

use gx_search::sim::MAX_CANDIDATES;
use gx_search::tree::{self, node::ONE};

/// Upper edges of the Q-gap and Q-span bins after the first (exactly 0), in
/// thousandths of the pot; the last bin holds everything above the last edge.
const EDGES: [i128; 6] = [5, 10, 20, 50, 100, 200];

/// Bins of a Q-gap or Q-span histogram.
const Q_BINS: usize = EDGES.len() + 2;

/// Bins of the visit-share histogram: tenths, a share of 1 in the last.
const SHARE_BINS: usize = 10;

/// One seat's (or one arm name's) histograms.
#[derive(Clone)]
pub(super) struct Tally {
    searches: u64,
    gap: [u64; Q_BINS],
    span: [u64; Q_BINS],
    share: [u64; SHARE_BINS],
    /// The summed gaps, in Q16.
    gap_sum: i128,
}

/// The bin of a non-negative Q16 difference.
fn q_bin(d: i128) -> usize {
    if d <= 0 {
        return 0;
    }
    1 + EDGES.iter().take_while(|&&t| d * 1000 > t * ONE).count()
}

impl Tally {
    pub(super) const ZERO: Tally = Tally {
        searches: 0,
        gap: [0; Q_BINS],
        span: [0; Q_BINS],
        share: [0; SHARE_BINS],
        gap_sum: 0,
    };

    /// Adds one search's root, when the tree chose it by visits.
    pub(super) fn add(&mut self, o: &tree::Outcome) {
        let n = usize::from(o.root_n).min(MAX_CANDIDATES);
        if !o.searched || o.stopped || n < 2 {
            return;
        }
        // The choice: the most visits, ties to candidate order (`choose`).
        let mut pick = 0;
        for k in 1..n {
            if o.root_visits[k] > o.root_visits[pick] {
                pick = k;
            }
        }
        let (mut lo, mut hi, mut total) = (i128::MAX, i128::MIN, 0u64);
        for k in (0..n).filter(|&k| o.root_visits[k] > 0) {
            let q = i128::from(o.root_q[k]);
            lo = lo.min(q);
            hi = hi.max(q);
            total += u64::from(o.root_visits[k]);
        }
        if total == 0 {
            return;
        }
        let gap = hi - i128::from(o.root_q[pick]);
        self.searches += 1;
        self.gap[q_bin(gap)] += 1;
        self.span[q_bin(hi - lo)] += 1;
        let tenth = (u64::from(o.root_visits[pick]) * 10 / total) as usize;
        self.share[tenth.min(SHARE_BINS - 1)] += 1;
        self.gap_sum += gap;
    }

    fn merge(&mut self, o: &Tally) {
        self.searches += o.searches;
        for (t, n) in self.gap.iter_mut().zip(&o.gap) {
            *t += n;
        }
        for (t, n) in self.span.iter_mut().zip(&o.span) {
            *t += n;
        }
        for (t, n) in self.share.iter_mut().zip(&o.share) {
            *t += n;
        }
        self.gap_sum += o.gap_sum;
    }
}

/// The run's tallies by arm name, in the order the arms first finished a game.
static RUN: Mutex<Vec<(String, Tally)>> = Mutex::new(Vec::new());

/// Adds a dropped arm's tally to the run's.
pub(super) fn merge(name: &str, t: &Tally) {
    if t.searches == 0 {
        return;
    }
    let mut run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    match run.iter_mut().find(|(n, _)| n == name) {
        Some((_, sum)) => sum.merge(t),
        None => run.push((name.to_owned(), t.clone())),
    }
}

/// A histogram as `label count (percent)` pairs.
fn hist(labels: &[String], counts: &[u64], total: u64) -> String {
    let parts: Vec<String> = labels
        .iter()
        .zip(counts)
        .map(|(l, &c)| format!("{l} {c} ({:.1}%)", 100.0 * c as f64 / total.max(1) as f64))
        .collect();
    parts.join(", ")
}

/// The Q bins' labels.
fn q_labels() -> Vec<String> {
    let mut l = vec!["0".to_owned()];
    l.extend(EDGES.iter().map(|t| format!("<={}", *t as f64 / 1000.0)));
    l.push(format!(">{}", EDGES[EDGES.len() - 1] as f64 / 1000.0));
    l
}

/// One arm's line.
fn line(name: &str, t: &Tally) -> String {
    let share: Vec<String> = (0..SHARE_BINS)
        .map(|b| format!("{:.1}-{:.1}", b as f64 / 10.0, (b + 1) as f64 / 10.0))
        .collect();
    let mean = t.gap_sum as f64 / ONE as f64 / t.searches.max(1) as f64;
    format!(
        "pair: qgap: {name}: {} searches; Q-gap (best minus chosen, win share) mean {mean:.4}: {}; \
         chosen visit share: {}; Q span: {}",
        t.searches,
        hist(&q_labels(), &t.gap, t.searches),
        hist(&share, &t.share, t.searches),
        hist(&q_labels(), &t.span, t.searches),
    )
}

/// The `--report qgap` lines, one per arm that searched, or one saying none
/// did.
pub fn report() -> String {
    let run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    if run.is_empty() {
        return "pair: qgap: no tree search chose by visits".to_owned();
    }
    let lines: Vec<String> = run.iter().map(|(n, t)| line(n, t)).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use gx_search::tree::Outcome;

    use super::{ONE, Tally, line, q_bin};

    #[test]
    fn a_bin_is_the_first_edge_at_or_above() {
        assert_eq!(q_bin(0), 0);
        assert_eq!(q_bin(-3), 0);
        assert_eq!(q_bin(1), 1);
        assert_eq!(q_bin(ONE * 5 / 1000), 1);
        assert_eq!(q_bin(ONE * 5 / 1000 + 1), 2);
        assert_eq!(q_bin(ONE / 5), 6);
        assert_eq!(q_bin(ONE / 5 + 1), 7);
    }

    #[test]
    fn a_root_adds_its_gap_share_and_span() {
        let mut o = Outcome {
            searched: true,
            scored: 10,
            root_n: 3,
            ..Outcome::default()
        };
        o.root_visits[..3].copy_from_slice(&[6, 4, 0]);
        let q = |w: f64| (w * ONE as f64) as i64;
        o.root_q[..3].copy_from_slice(&[q(0.30), q(0.33), q(0.9)]);
        let mut t = Tally::ZERO;
        t.add(&o);
        // The unvisited third candidate counts in neither the gap nor the span.
        assert_eq!(t.searches, 1);
        assert_eq!(t.gap[4], 1, "a gap of 0.03: {:?}", t.gap);
        assert_eq!(t.span[4], 1);
        assert_eq!(t.share[6], 1);
        o.stopped = true;
        t.add(&o);
        assert_eq!(t.searches, 1, "a stopped search chose the base answer");
        assert!(line("search-tree-25", &t).starts_with(
            "pair: qgap: search-tree-25: 1 searches; Q-gap (best minus chosen, win share) \
             mean 0.0300: 0 0 (0.0%), <=0.005 0 (0.0%), <=0.01 0 (0.0%), <=0.02 0 (0.0%), \
             <=0.05 1 (100.0%)"
        ));
    }
}
