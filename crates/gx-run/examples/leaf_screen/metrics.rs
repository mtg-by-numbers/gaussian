//! The screen's measures, each a pure function of rows: calibration of a
//! share vector against who won, and whether a leaf ranks sibling edges the
//! way their playouts do.
//!
//! - **Brier**: `sum_s (p_s - y_s)^2` for shares `p` (adding to 1) and the
//!   outcome `y` (the win share each seat took: 1 to a sole winner, `1/k` to
//!   each of `k`). Equal shares against one winner score 0.75.
//! - **Log loss**: `-sum_s y_s ln p_s`, `p` clamped at [`FLOOR`]. Equal shares
//!   score `ln 4`.
//! - **Top-1 agreement**: the leaf's best edge is one of the truth's best.
//! - **Regret**: the truth of the truth's best edge less the truth of the
//!   leaf's best edge (its first, on a tie): what trusting the leaf costs.
//! - **A pick** (a search arm's choice, C05): top-1 when the chosen edge's
//!   truth is at least the candidates' best, and regret that best less it
//!   (below zero when the choice beat every candidate from outside them).
//! - **Kendall tau-b** between the leaf's values and the truths over the
//!   edges; `None` when either side is all ties.

/// The smallest share a log loss reads: one unit of the pot.
pub const FLOOR: f64 = 1.0 / 65_536.0;

/// The Brier score of shares `p` against outcome `y`.
pub fn brier(p: &[f64], y: &[f64]) -> f64 {
    p.iter().zip(y).map(|(p, y)| (p - y) * (p - y)).sum()
}

/// The log loss of shares `p` against outcome `y`.
pub fn log_loss(p: &[f64], y: &[f64]) -> f64 {
    -p.iter()
        .zip(y)
        .filter(|&(_, &y)| y > 0.0)
        .map(|(&p, &y)| y * p.max(FLOOR).ln())
        .sum::<f64>()
}

/// The index of the largest value, the first on a tie; `None` when empty.
fn best(v: &[f64]) -> Option<usize> {
    let mut at = None;
    for (i, &x) in v.iter().enumerate() {
        if at.is_none_or(|j: usize| x > v[j]) {
            at = Some(i);
        }
    }
    at
}

/// Whether the leaf's best edge is one of the truth's best edges.
pub fn top1(pred: &[f64], truth: &[f64]) -> Option<bool> {
    let (p, t) = (best(pred)?, best(truth)?);
    Some(truth[p] >= truth[t])
}

/// The truth of the truth's best edge less the truth of the leaf's best.
pub fn regret(pred: &[f64], truth: &[f64]) -> Option<f64> {
    let (p, t) = (best(pred)?, best(truth)?);
    Some(truth[t] - truth[p])
}

/// A choice whose truth is `v`, against the candidates' `truth`: whether it
/// is one of the best, and its regret; `None` when there is no candidate.
pub fn pick(truth: &[f64], v: f64) -> Option<(bool, f64)> {
    let t = truth[best(truth)?];
    Some((v >= t, t - v))
}

/// Kendall's tau-b of `pred` against `truth`; `None` when either is all ties
/// (or there are fewer than two edges).
pub fn tau(pred: &[f64], truth: &[f64]) -> Option<f64> {
    let n = pred.len().min(truth.len());
    let (mut conc, mut disc, mut tie_p, mut tie_t) = (0i64, 0i64, 0i64, 0i64);
    for i in 0..n {
        for j in i + 1..n {
            let (dp, dt) = (pred[i] - pred[j], truth[i] - truth[j]);
            match (dp == 0.0, dt == 0.0) {
                (true, true) => {}
                (true, false) => tie_p += 1,
                (false, true) => tie_t += 1,
                (false, false) if (dp > 0.0) == (dt > 0.0) => conc += 1,
                (false, false) => disc += 1,
            }
        }
    }
    let (a, b) = ((conc + disc + tie_p) as f64, (conc + disc + tie_t) as f64);
    // A side with no untied pair has no ranking to compare.
    if conc + disc + tie_t == 0 || conc + disc + tie_p == 0 {
        return None;
    }
    Some((conc - disc) as f64 / (a * b).sqrt())
}

/// A mean and how many values it is over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mean {
    sum: f64,
    n: u64,
}

impl Mean {
    /// Adds one value.
    pub fn add(&mut self, x: f64) {
        self.sum += x;
        self.n += 1;
    }

    /// The mean; `None` over nothing.
    pub fn get(&self) -> Option<f64> {
        (self.n > 0).then(|| self.sum / self.n as f64)
    }

    /// How many values.
    pub fn count(&self) -> u64 {
        self.n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WON_BY_0: [f64; 4] = [1.0, 0.0, 0.0, 0.0];

    #[test]
    fn a_perfect_forecast_scores_zero_and_equal_shares_score_the_baselines() {
        assert_eq!(brier(&WON_BY_0, &WON_BY_0), 0.0);
        assert_eq!(log_loss(&WON_BY_0, &WON_BY_0), 0.0);
        let equal = [0.25; 4];
        assert!((brier(&equal, &WON_BY_0) - 0.75).abs() < 1e-12);
        assert!((log_loss(&equal, &WON_BY_0) - 4f64.ln()).abs() < 1e-12);
    }

    #[test]
    fn a_two_way_draw_is_scored_against_both_halves() {
        let draw = [0.5, 0.5, 0.0, 0.0];
        assert_eq!(brier(&draw, &draw), 0.0);
        assert!((log_loss(&draw, &draw) - 2f64.ln()).abs() < 1e-12);
        let equal = [0.25; 4];
        assert!((brier(&equal, &draw) - 0.25).abs() < 1e-12);
        assert!((log_loss(&equal, &draw) - 4f64.ln()).abs() < 1e-12);
    }

    #[test]
    fn a_share_of_zero_for_the_winner_is_clamped() {
        let wrong = [0.0, 1.0, 0.0, 0.0];
        assert!((log_loss(&wrong, &WON_BY_0) - 65_536f64.ln()).abs() < 1e-9);
        assert!((brier(&wrong, &WON_BY_0) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn rankings_equal_reversed_and_one_swap() {
        let truth = [0.1, 0.4, 0.2, 0.9];
        // The same order: every pair agrees.
        assert_eq!(tau(&[1.0, 4.0, 2.0, 9.0], &truth), Some(1.0));
        assert_eq!(top1(&[1.0, 4.0, 2.0, 9.0], &truth), Some(true));
        assert_eq!(regret(&[1.0, 4.0, 2.0, 9.0], &truth), Some(0.0));
        // Reversed: every pair disagrees, and the leaf picks the worst edge.
        assert_eq!(tau(&[9.0, 2.0, 4.0, 1.0], &truth), Some(-1.0));
        assert_eq!(top1(&[9.0, 2.0, 4.0, 1.0], &truth), Some(false));
        assert!((regret(&[9.0, 2.0, 4.0, 1.0], &truth).unwrap() - 0.8).abs() < 1e-12);
        // One swap of the top two: five of six pairs agree.
        let t = tau(&[1.0, 9.0, 2.0, 4.0], &truth).unwrap();
        assert!((t - 4.0 / 6.0).abs() < 1e-12, "{t}");
        assert!((regret(&[1.0, 9.0, 2.0, 4.0], &truth).unwrap() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_pick_is_a_best_edge_or_what_it_gives_up() {
        let truth = [0.1, 0.4, 0.2];
        assert_eq!(pick(&truth, 0.4), Some((true, 0.0)));
        let (top, r) = pick(&truth, 0.1).unwrap();
        assert!(!top && (r - 0.3).abs() < 1e-12);
        // A choice from outside the candidates may beat them all.
        let (top, r) = pick(&truth, 0.5).unwrap();
        assert!(top && (r + 0.1).abs() < 1e-12);
        assert_eq!(pick(&[], 0.5), None);
    }

    #[test]
    fn ties_are_no_ranking() {
        // A leaf that scores every edge alike ranks nothing; it picks the
        // first, and its regret is what the first edge gives up.
        assert_eq!(tau(&[5.0; 3], &[0.1, 0.2, 0.3]), None);
        assert_eq!(top1(&[5.0; 3], &[0.1, 0.2, 0.3]), Some(false));
        assert!((regret(&[5.0; 3], &[0.1, 0.2, 0.3]).unwrap() - 0.2).abs() < 1e-12);
        // Truths all alike: any pick is a best pick.
        assert_eq!(tau(&[1.0, 2.0], &[0.5, 0.5]), None);
        assert_eq!(top1(&[1.0, 2.0], &[0.5, 0.5]), Some(true));
        assert_eq!(top1(&[], &[]), None);
        // Tied at the top of the truth: either of the two is a best pick.
        assert_eq!(top1(&[0.0, 1.0], &[0.7, 0.7]), Some(true));
    }
}
