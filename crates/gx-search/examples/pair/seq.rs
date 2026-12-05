//! A sequential read of a paired run (LEAF-5): after each seed block, is the
//! candidate's mean the null or the null plus a stated gain?
//!
//! Report only, and off unless `--seq DELTA` asks for it. The owner's rule
//! (at least 50 seeds, the 1.96 interval's low end above 0.25) is untouched:
//! this prints beside it.
//!
//! The test is the sequential likelihood ratio of two normal means with the
//! sample variance in place of the true one, the form engine testing uses:
//!
//! ```text
//! llr(n) = n * delta * (mean - null - delta / 2) / var
//! ```
//!
//! over the first `n` blocks, read from block [`START`] on. The run accepts
//! the gain at `llr >= ln(19 * tried)` and rejects it at `llr <= -ln(19)`:
//! 5% each way for one arm, and the accept side tightened by the number of
//! arms tried in the family (Bonferroni), since some arm of many passes by
//! luck. A verdict depends only on completed blocks in seed order, so a run
//! that stops on it stops at the same seed however it was scheduled.

/// The first block count at which a verdict is read: below it the sample
/// variance says too little.
pub const START: usize = 10;

/// What the blocks so far say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The mean is the null plus the gain.
    Accept,
    /// The mean is the null.
    Reject,
    /// Neither bound was reached.
    Undecided,
}

/// A sequential read: the verdict, the blocks it took and the ratio there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seq {
    /// The verdict at `blocks`.
    pub verdict: Verdict,
    /// The blocks read when the verdict fell, or all of them when undecided.
    pub blocks: usize,
    /// The log-likelihood ratio there; `None` below two blocks.
    pub llr: Option<f64>,
    /// The gain tested for.
    pub delta: f64,
    /// The arms tried in the family.
    pub tried: u32,
}

/// The accept bound for `tried` arms: `ln(19 * tried)`.
pub fn accept_at(tried: u32) -> f64 {
    (19.0 * f64::from(tried.max(1))).ln()
}

/// The reject bound: `-ln(19)`.
pub fn reject_at() -> f64 {
    -(19.0f64).ln()
}

/// The log-likelihood ratio of mean `null + delta` against mean `null` over
/// `blocks`, with the sample variance; `None` below two blocks. A sample with
/// no spread answers the sign of `mean - null - delta / 2` at infinity (and 0
/// on the line itself).
pub fn llr(blocks: &[f64], null: f64, delta: f64) -> Option<f64> {
    let n = blocks.len();
    if n < 2 {
        return None;
    }
    let count = n as f64;
    let mean = blocks.iter().sum::<f64>() / count;
    let var = blocks.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (count - 1.0);
    let lead = mean - null - delta / 2.0;
    if var > 0.0 {
        Some(count * delta * lead / var)
    } else if lead.abs() < 1e-12 {
        Some(0.0)
    } else {
        Some(f64::INFINITY.copysign(lead))
    }
}

/// Reads `blocks` in order from [`START`] and stops at the first bound.
pub fn walk(blocks: &[f64], null: f64, delta: f64, tried: u32) -> Seq {
    let (up, down) = (accept_at(tried), reject_at());
    for n in START..=blocks.len() {
        let Some(l) = llr(&blocks[..n], null, delta) else {
            continue;
        };
        let verdict = if l >= up {
            Verdict::Accept
        } else if l <= down {
            Verdict::Reject
        } else {
            continue;
        };
        return Seq {
            verdict,
            blocks: n,
            llr: Some(l),
            delta,
            tried,
        };
    }
    Seq {
        verdict: Verdict::Undecided,
        blocks: blocks.len(),
        llr: llr(blocks, null, delta),
        delta,
        tried,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` blocks alternating `lo` and `hi`.
    fn alternating(n: usize, lo: f64, hi: f64) -> Vec<f64> {
        (0..n).map(|i| if i % 2 == 0 { lo } else { hi }).collect()
    }

    #[test]
    fn the_bounds_are_five_percent_each_way() {
        assert!((accept_at(1) - 19f64.ln()).abs() < 1e-12);
        assert!((reject_at() + 19f64.ln()).abs() < 1e-12);
        assert!((accept_at(3) - 57f64.ln()).abs() < 1e-12);
        assert_eq!(accept_at(0), accept_at(1));
    }

    #[test]
    fn the_ratio_is_the_formula() {
        // Four blocks 0.2, 0.4, 0.2, 0.4: mean 0.3, variance 0.04 / 3.
        let b = [0.2, 0.4, 0.2, 0.4];
        let want = 4.0 * 0.05 * (0.3 - 0.25 - 0.025) / (0.04 / 3.0);
        assert!((llr(&b, 0.25, 0.05).unwrap() - want).abs() < 1e-9);
        assert_eq!(llr(&[0.3], 0.25, 0.05), None);
        assert_eq!(llr(&[0.275, 0.275], 0.25, 0.05), Some(0.0));
        assert_eq!(llr(&[0.5, 0.5], 0.25, 0.05), Some(f64::INFINITY));
        assert_eq!(llr(&[0.0, 0.0], 0.25, 0.05), Some(f64::NEG_INFINITY));
    }

    #[test]
    fn seq_crosses_at_the_stated_block_and_not_before() {
        // Blocks alternating 0.25 and 0.45: mean 0.35 at every even count,
        // sample variance 0.01 * n / (n - 1). llr(n) = n * 0.05 * 0.075 /
        // var = 0.375 * (n - 1) at even n: 3.375 at 10, above ln 19 = 2.944.
        let b = alternating(40, 0.25, 0.45);
        let s = walk(&b, 0.25, 0.05, 1);
        assert_eq!((s.verdict, s.blocks), (Verdict::Accept, START));
        // With six arms tried the bound is ln 114 = 4.736: 0.375 * (n - 1)
        // first reaches it at n = 14 (4.875); the odd counts between carry
        // the lower mean and fall short.
        let s = walk(&b, 0.25, 0.05, 6);
        assert_eq!((s.verdict, s.blocks), (Verdict::Accept, 14));
        assert!(s.llr.unwrap() >= accept_at(6));
        assert!(llr(&b[..12], 0.25, 0.05).unwrap() < accept_at(6));
    }

    #[test]
    fn a_run_at_the_null_is_rejected_and_a_noisy_one_is_undecided() {
        let at_null = alternating(40, 0.15, 0.35);
        let s = walk(&at_null, 0.25, 0.05, 1);
        assert_eq!(s.verdict, Verdict::Reject);
        assert!(s.blocks >= START && s.llr.unwrap() <= reject_at());
        // Mean on the line between the two hypotheses: the ratio stays 0.
        let between = alternating(40, 0.075, 0.475);
        let s = walk(&between, 0.25, 0.05, 1);
        assert_eq!((s.verdict, s.blocks), (Verdict::Undecided, 40));
        // Fewer than START blocks are never read.
        let s = walk(&[0.9; 9], 0.25, 0.05, 1);
        assert_eq!((s.verdict, s.blocks), (Verdict::Undecided, 9));
    }
}
