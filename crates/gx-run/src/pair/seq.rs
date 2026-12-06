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
//! over the first `n` blocks, read from block `start` on ([`START`] unless
//! `--seq-start` says otherwise). Without a `--seq-*` setting the run accepts
//! the gain at `llr >= ln(19 * tried)` and rejects it at `llr <= -ln(19)`:
//! 5% each way for one arm, and the accept side tightened by the number of
//! arms tried in the family (Bonferroni), since some arm of many passes by
//! luck. A verdict depends only on completed blocks in seed order, so a run
//! that stops on it stops at the same seed however it was scheduled.
//!
//! Every number of the read is a setting ([`Bounds`]; a `--seq-*` flag or a
//! `[rule]` key, [`rule`]; the default-move rule's design, chunk R1), defaults as above: Wald's
//! bounds for stated error rates, the start, a cap on the blocks read, and
//! the `trunc` shape, a fitted accept bound before the cap and on the cap's
//! block a cut (accept iff `llr > cut`), so every read decides by its cap.
//! The cap counts blocks: with today's stall handling a seed whose four games
//! all stalled gives no block.

pub mod rule;

/// The first block count at which a verdict is read by default: below it the
/// sample variance says too little.
pub const START: usize = 10;

/// The error rate each way when `--seq-alpha` and `--seq-beta` are not given.
const DEFAULT_ERROR: f64 = 0.05;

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

/// The shape of the bounds (`--seq-bounds`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Wald's flat bounds; undecided at the cap stays undecided.
    Wald,
    /// Flat bounds with a fitted accept bound, and a final cut on the cap's
    /// block: there the read accepts iff the ratio exceeds `cut`.
    Trunc {
        /// The accept bound before the cap.
        accept: f64,
        /// The cut on the cap's block.
        cut: f64,
    },
}

/// Every setting of a sequential read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    /// The arms tried in the family (`--tried`).
    pub tried: u32,
    /// `--seq-alpha`: the false-accept rate, before the division by `tried`;
    /// `None` is today's 0.05.
    pub alpha: Option<f64>,
    /// `--seq-beta`: the false-reject rate; `None` is today's 0.05.
    pub beta: Option<f64>,
    /// `--seq-start`: the first block a verdict is read at.
    pub start: usize,
    /// `--seq-cap`: the most blocks read; `None` reads every block.
    pub cap: Option<usize>,
    /// `--seq-bounds`.
    pub shape: Shape,
    /// A `--seq-*` setting was given: the document and the summary then
    /// carry the settings. Without one both are as they always were.
    pub stated: bool,
    /// `statistic = "place"`: the read is on mean place, for a fall.
    pub place: bool,
    /// `null`: the statistic's null; `None` is 0.25, or 2.5 for place.
    pub null: Option<f64>,
    /// `place_win_margin`: a place read also reads win share for no worse
    /// than 0.25 less this (the compound read).
    pub margin: Option<f64>,
    /// `stall_policy = "drop-seed"`: a seed with a stalled game gives no
    /// block, and counts toward the cap as a seed played.
    pub drop_seed: bool,
    /// `stall_worst_fill`: an accept also holds with each dropped block at
    /// the statistic's worst value (win share 0, place 4).
    pub worst_fill: bool,
}

impl Bounds {
    /// Today's read: 5% each way, from block [`START`], no cap, `tried` arms.
    pub fn today(tried: u32) -> Self {
        Self {
            tried,
            alpha: None,
            beta: None,
            start: START,
            cap: None,
            shape: Shape::Wald,
            stated: false,
            place: false,
            null: None,
            margin: None,
            drop_seed: false,
            worst_fill: false,
        }
    }

    /// Any R1b setting of the read was given: the document names them.
    pub fn stated_b(&self) -> bool {
        self.place || self.null.is_some() || self.margin.is_some() || self.worst_fill
    }

    /// The statistic's null.
    pub fn null(&self) -> f64 {
        self.null.unwrap_or(if self.place { 2.5 } else { 0.25 })
    }

    /// `alpha` and `beta` when either is stated; `None` for today's 5% each
    /// way, whose bounds keep their old form, `ln(19 * tried)` and `-ln(19)`.
    fn rates(&self) -> Option<(f64, f64)> {
        let given = self.alpha.is_some() || self.beta.is_some();
        given.then(|| {
            let or = |x: Option<f64>| x.unwrap_or(DEFAULT_ERROR);
            (or(self.alpha), or(self.beta))
        })
    }

    /// The accept bound before the cap: `trunc`'s fitted one, or Wald's,
    /// `ln((1 - beta) * tried / alpha)`.
    pub fn accept_at(&self) -> f64 {
        let k = f64::from(self.tried.max(1));
        match (self.shape, self.rates()) {
            (Shape::Trunc { accept, .. }, _) => accept,
            (Shape::Wald, None) => (19.0 * k).ln(),
            (Shape::Wald, Some((a, b))) => ((1.0 - b) * k / a).ln(),
        }
    }

    /// The reject bound, Wald's for both shapes: `ln(beta / (1 - alpha))`.
    pub fn reject_at(&self) -> f64 {
        self.rates()
            .map_or(-(19.0f64).ln(), |(a, b)| (b / (1.0 - a)).ln())
    }

    /// The cut on the cap's block, for `trunc`.
    pub fn cut_at(&self) -> Option<f64> {
        match self.shape {
            Shape::Wald => None,
            Shape::Trunc { cut, .. } => Some(cut),
        }
    }

    /// The verdict on `n` seeds whose ratio is `l`, `Undecided` between the
    /// bounds. On the cap's seed a `trunc` read decides: accept iff `l` is
    /// above the cut. An accept also needs the worst fill's ratio `fill`
    /// there; a reject never does.
    fn verdict(&self, n: usize, l: f64, fill: Option<f64>) -> Verdict {
        let up = fill.map_or(l, |f| f.min(l));
        match self.cut_at() {
            Some(cut) if self.cap == Some(n) && up > cut => Verdict::Accept,
            Some(_) if self.cap == Some(n) => Verdict::Reject,
            _ if up >= self.accept_at() => Verdict::Accept,
            _ if l <= self.reject_at() => Verdict::Reject,
            _ => Verdict::Undecided,
        }
    }

    /// The schedule may stop after these seeds (`read`'s series): the read
    /// has a verdict, or it has read its cap.
    pub fn done(&self, win: &[Option<f64>], place: &[Option<f64>], delta: f64) -> bool {
        let played = if self.drop_seed {
            win.len()
        } else {
            win.iter().flatten().count()
        };
        self.cap.is_some_and(|c| played >= c)
            || read(win, place, delta, self).verdict != Verdict::Undecided
    }
}

/// The settings as given (`rule::Given` writes them, by flag or by a
/// `[rule]` table), before they are checked together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flags {
    delta: Option<f64>,
    tried: Option<u32>,
    alpha: Option<f64>,
    beta: Option<f64>,
    start: Option<usize>,
    cap: Option<usize>,
    bounds: Option<String>,
    accept: Option<f64>,
    cut: Option<f64>,
    place: Option<bool>,
    null: Option<f64>,
    margin: Option<f64>,
    drop_seed: Option<bool>,
    worst_fill: Option<bool>,
    /// A `--seq-*` setting was given.
    stated: bool,
}

impl Flags {
    /// The gain `--seq` reads for, and the read's settings over `seeds`
    /// seeds (`--tried` 1 unless given). A `--seq-*` setting needs `--seq`;
    /// `trunc` needs `--seq-accept-at`, `--seq-cut-at` and a
    /// `--seq-cap` the seed range reaches; the accept bound and the cut lie
    /// above the reject bound; the start is at most the cap.
    pub fn read(self, seeds: u64) -> Result<(Option<f64>, Bounds), String> {
        let delta = self.delta;
        let mut b = Bounds::today(self.tried.unwrap_or(1));
        b.drop_seed = self.drop_seed == Some(true);
        if !self.stated {
            return Ok((delta, b));
        }
        if delta.is_none() {
            return Err("a --seq-* setting needs --seq DELTA".to_owned());
        }
        b.alpha = self.alpha;
        b.beta = self.beta;
        b.start = self.start.unwrap_or(START);
        b.cap = self.cap;
        b.stated = true;
        b.place = self.place == Some(true);
        (b.null, b.margin, b.worst_fill) = (self.null, self.margin, self.worst_fill == Some(true));
        if b.margin.is_some() && !b.place {
            return Err("--seq-place-win-margin needs --seq-statistic place".to_owned());
        }
        if let Some(cap) = b.cap
            && b.start > cap
        {
            return Err(format!("--seq-start {} is past --seq-cap {cap}", b.start));
        }
        let trunc = self.bounds.as_deref() == Some("trunc");
        if !trunc {
            if self.accept.is_some() || self.cut.is_some() {
                return Err("--seq-accept-at and --seq-cut-at need --seq-bounds trunc".to_owned());
            }
            return Ok((delta, b));
        }
        let (Some(accept), Some(cut), Some(cap)) = (self.accept, self.cut, b.cap) else {
            return Err(
                "--seq-bounds trunc needs --seq-accept-at, --seq-cut-at and --seq-cap".to_owned(),
            );
        };
        if cap < 2 || cap as u64 > seeds {
            return Err(format!(
                "--seq-cap {cap}: a trunc read decides on its cap's block, so the cap is at \
                 least 2 and within the {seeds} seeds of --seeds"
            ));
        }
        let reject = b.reject_at();
        if accept <= reject || cut <= reject {
            return Err(format!(
                "--seq-accept-at {accept} and --seq-cut-at {cut} lie above the reject bound {reject:.3}"
            ));
        }
        b.shape = Shape::Trunc { accept, cut };
        Ok((delta, b))
    }
}

/// A sequential read: the verdict, the blocks it took and the ratio there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seq {
    /// The verdict at `blocks`.
    pub verdict: Verdict,
    /// The blocks read when the verdict fell, or all of them (up to the
    /// cap) when undecided.
    pub blocks: usize,
    /// The log-likelihood ratio there; `None` below two blocks.
    pub llr: Option<f64>,
    /// The gain tested for.
    pub delta: f64,
    /// The read's settings.
    pub bounds: Bounds,
    /// The compound read's win-share half, with `place_win_margin`.
    pub win: Option<Half>,
}

/// One half of a compound read: its verdict, its blocks and its ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Half {
    pub verdict: Verdict,
    pub blocks: usize,
    pub llr: Option<f64>,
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

/// Reads `blocks` in order from the start and stops at the first bound, or
/// at the cap.
#[cfg(test)]
pub fn walk(blocks: &[f64], null: f64, delta: f64, b: &Bounds) -> Seq {
    let seeds: Vec<Option<f64>> = blocks.iter().copied().map(Some).collect();
    walk_seeds(&seeds, None, null, delta, b)
}

/// Reads one block a seed played (`None` for a dropped seed) in seed order
/// from the start, and stops at the first bound, or at the cap, which counts
/// seeds played. With `fill`, an accept also holds with each dropped block
/// read as `fill`.
pub fn walk_seeds(
    seeds: &[Option<f64>],
    fill: Option<f64>,
    null: f64,
    delta: f64,
    b: &Bounds,
) -> Seq {
    let last = b.cap.map_or(seeds.len(), |c| c.min(seeds.len()));
    let (mut read, mut filled) = (Vec::with_capacity(last), Vec::with_capacity(last));
    for (i, x) in seeds[..last].iter().enumerate() {
        read.extend(*x);
        filled.push(x.or(fill).unwrap_or(0.0));
        let Some(l) = llr(&read, null, delta).filter(|_| read.len() >= b.start) else {
            continue;
        };
        let worst = fill.and_then(|_| llr(&filled, null, delta));
        let verdict = b.verdict(i + 1, l, worst);
        if verdict != Verdict::Undecided {
            return Seq {
                verdict,
                blocks: read.len(),
                llr: Some(l),
                delta,
                bounds: *b,
                win: None,
            };
        }
    }
    let llr = llr(&read, null, delta);
    Seq {
        verdict: Verdict::Undecided,
        blocks: read.len(),
        llr,
        delta,
        bounds: *b,
        win: None,
    }
}

/// The read of a run by seed played (`None` where `drop-seed` dropped the
/// seed): win share, or place for a fall (negated, so a gain is above the
/// null), and with `place_win_margin` the compound read, which rejects at
/// the first reject of either half and accepts once both have.
pub fn read(win: &[Option<f64>], place: &[Option<f64>], delta: f64, b: &Bounds) -> Seq {
    let keep = |s: &[Option<f64>], sign: f64| -> Vec<Option<f64>> {
        let s = s.iter().map(|x| x.map(|v| sign * v));
        if b.drop_seed {
            s.collect()
        } else {
            s.flatten().map(Some).collect()
        }
    };
    let fill = |worst: f64| b.worst_fill.then_some(worst);
    if !b.place {
        return walk_seeds(&keep(win, 1.0), fill(0.0), b.null(), delta, b);
    }
    let s = walk_seeds(&keep(place, -1.0), fill(-4.0), -b.null(), delta, b);
    let Some(m) = b.margin else {
        return s;
    };
    let w = walk_seeds(&keep(win, 1.0), fill(0.0), 0.25 - m, m, b);
    let half = Half {
        verdict: w.verdict,
        blocks: w.blocks,
        llr: w.llr,
    };
    let rejects = [&s, &w]
        .into_iter()
        .filter(|h| h.verdict == Verdict::Reject);
    let (verdict, blocks) = match rejects.map(|h| h.blocks).min() {
        Some(n) => (Verdict::Reject, n),
        None if s.verdict == Verdict::Accept && w.verdict == Verdict::Accept => {
            (Verdict::Accept, s.blocks.max(w.blocks))
        }
        None => (Verdict::Undecided, s.blocks.max(w.blocks)),
    };
    Seq {
        verdict,
        blocks,
        win: Some(half),
        ..s
    }
}

#[cfg(test)]
mod read_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every block a seed played.
    fn some(blocks: &[f64]) -> Vec<Option<f64>> {
        blocks.iter().copied().map(Some).collect()
    }

    /// `n` blocks alternating `lo` and `hi`.
    fn alternating(n: usize, lo: f64, hi: f64) -> Vec<f64> {
        (0..n).map(|i| if i % 2 == 0 { lo } else { hi }).collect()
    }

    /// Today's read for `tried` arms.
    fn today(tried: u32) -> Bounds {
        Bounds::today(tried)
    }

    /// A read with the error targets `alpha` and `beta`, `tried` arms.
    fn rates(alpha: f64, beta: f64, tried: u32) -> Bounds {
        Bounds {
            alpha: Some(alpha),
            beta: Some(beta),
            ..Bounds::today(tried)
        }
    }

    /// A `trunc` read from block 20 to `cap`: accept bound `accept`, cut
    /// `cut`, Wald's reject bound for `alpha` and `beta`.
    fn trunc(alpha: f64, beta: f64, tried: u32, cap: usize, accept: f64, cut: f64) -> Bounds {
        Bounds {
            start: 20,
            cap: Some(cap),
            shape: Shape::Trunc { accept, cut },
            stated: true,
            ..rates(alpha, beta, tried)
        }
    }

    #[test]
    fn the_bounds_are_five_percent_each_way() {
        assert!((today(1).accept_at() - 19f64.ln()).abs() < 1e-12);
        assert!((today(1).reject_at() + 19f64.ln()).abs() < 1e-12);
        assert!((today(3).accept_at() - 57f64.ln()).abs() < 1e-12);
        assert_eq!(today(0).accept_at(), today(1).accept_at());
        // Stated at 0.05 each, Wald's formula gives the same bounds.
        for k in 1..=8 {
            let (a, b) = (today(k), rates(0.05, 0.05, k));
            assert!((a.accept_at() - b.accept_at()).abs() < 1e-12, "{k}");
            assert!((a.reject_at() - b.reject_at()).abs() < 1e-12, "{k}");
        }
    }

    /// Wald's bounds as the simulation computed them (`math.log` of the same
    /// expressions): the `wald` entry of `rule/sim/s3-calib-{gate, gate3,
    /// confirm, guard}.json`, design.md section 3.4.
    #[test]
    fn wald_bounds_are_the_simulations() {
        let cases = [
            // (alpha, beta, k, accept, reject), to 14 significant digits
            (0.05, 0.03, 1, 2.965_273_066_069_3, -3.455_264_602_932_4),
            (0.05, 0.03, 3, 4.063_885_354_737_4, -3.455_264_602_932_4),
            (0.025, 0.07, 1, 3.616_308_761_279_1, -2.633_942_228_948_5),
            (0.025, 0.10, 1, 3.583_518_938_456_1, -2.277_267_285_009_8),
        ];
        for (alpha, beta, k, up, down) in cases {
            let b = rates(alpha, beta, k);
            assert!((b.accept_at() - up).abs() < 1e-12, "{alpha} {beta} {k}");
            assert!((b.reject_at() - down).abs() < 1e-12, "{alpha} {beta} {k}");
            // `trunc` keeps Wald's reject bound and replaces the accept one.
            let t = trunc(alpha, beta, k, 200, 9.0, 0.5);
            assert_eq!((t.accept_at(), t.reject_at()), (9.0, b.reject_at()));
        }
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
        let s = walk(&b, 0.25, 0.05, &today(1));
        assert_eq!((s.verdict, s.blocks), (Verdict::Accept, START));
        // With six arms tried the bound is ln 114 = 4.736: 0.375 * (n - 1)
        // first reaches it at n = 14 (4.875); the odd counts between carry
        // the lower mean and fall short.
        let s = walk(&b, 0.25, 0.05, &today(6));
        assert_eq!((s.verdict, s.blocks), (Verdict::Accept, 14));
        assert!(s.llr.unwrap() >= today(6).accept_at());
        assert!(llr(&b[..12], 0.25, 0.05).unwrap() < today(6).accept_at());
        // From block 20 the first read is there: 0.375 * 19 = 7.125.
        let late = Bounds {
            start: 20,
            ..today(1)
        };
        assert_eq!(walk(&b, 0.25, 0.05, &late).blocks, 20);
    }

    #[test]
    fn a_run_at_the_null_is_rejected_and_a_noisy_one_is_undecided() {
        let at_null = alternating(40, 0.15, 0.35);
        let s = walk(&at_null, 0.25, 0.05, &today(1));
        assert_eq!(s.verdict, Verdict::Reject);
        assert!(s.blocks >= START && s.llr.unwrap() <= today(1).reject_at());
        // Mean on the line between the two hypotheses: the ratio stays 0.
        let between = alternating(40, 0.075, 0.475);
        let s = walk(&between, 0.25, 0.05, &today(1));
        assert_eq!((s.verdict, s.blocks), (Verdict::Undecided, 40));
        // Fewer than START blocks are never read.
        let s = walk(&[0.9; 9], 0.25, 0.05, &today(1));
        assert_eq!((s.verdict, s.blocks), (Verdict::Undecided, 9));
        // A Wald read with a cap reads no further, and stays undecided.
        let capped = Bounds {
            cap: Some(30),
            ..today(1)
        };
        let s = walk(&between, 0.25, 0.05, &capped);
        assert_eq!((s.verdict, s.blocks), (Verdict::Undecided, 30));
        assert_eq!(s.llr, llr(&between[..30], 0.25, 0.05));
        assert!(capped.done(&some(&between[..30]), &[], 0.05));
        assert!(!capped.done(&some(&between[..29]), &[], 0.05));
    }

    #[test]
    fn a_trunc_read_decides_on_its_caps_block_by_the_cut() {
        // On the line between the hypotheses the ratio is about 0 at every
        // even count (and slightly below at odd ones): no flat bound is
        // reached, so the cut decides on the cap's block.
        let between = alternating(40, 0.075, 0.475);
        for (cut, want) in [(-0.5, Verdict::Accept), (0.5, Verdict::Reject)] {
            let b = trunc(0.05, 0.03, 1, 30, 2.879, cut);
            let s = walk(&between, 0.25, 0.05, &b);
            assert_eq!((s.verdict, s.blocks), (want, 30), "{cut}");
            assert!(s.llr.is_some_and(|l| l.abs() < 1e-9), "{s:?}");
            assert!(b.done(&some(&between[..30]), &[], 0.05));
        }
        // The cut is strict: a ratio on it rejects, as in the simulation.
        let b = trunc(0.05, 0.03, 1, 30, 2.879, 0.5);
        assert_eq!(b.verdict(30, 0.5, None), Verdict::Reject);
        assert_eq!(b.verdict(30, 0.500_001, None), Verdict::Accept);
        assert_eq!(b.verdict(29, 0.500_001, None), Verdict::Undecided);
        // Short of the cap the cut is not read.
        let b = trunc(0.05, 0.03, 1, 30, 2.879, -0.5);
        assert_eq!(
            walk(&between[..29], 0.25, 0.05, &b).verdict,
            Verdict::Undecided
        );
        // Before the cap the raised accept bound holds: 0.375 * (n - 1) at
        // even n first reaches 4.494 at n = 14 (4.875); Wald's 2.965 would
        // have accepted at 10.
        let up = alternating(40, 0.25, 0.45);
        let b = Bounds {
            start: 10,
            ..trunc(0.05, 0.03, 3, 200, 4.494, 1.25)
        };
        let s = walk(&up, 0.25, 0.05, &b);
        assert_eq!((s.verdict, s.blocks), (Verdict::Accept, 14));
    }

    #[test]
    fn the_flags_default_to_todays_read_and_are_checked_together() {
        // `argv` as `--flag value` pairs, read for 2 arms over 300 seeds,
        // after `--seq 0.05` when `seq`.
        let parse = |argv: &str, seq: bool| {
            let line = [if seq { "--seq 0.05" } else { "" }, "--tried 2", argv].join(" ");
            let (mut f, words) = (
                rule::Given::default(),
                line.split_whitespace().collect::<Vec<_>>(),
            );
            for pair in words.chunks(2) {
                assert!(f.take(pair[0], pair[1])?, "{pair:?}");
            }
            f.read(300).map(|r| r.bounds)
        };
        assert_eq!(parse("", true), Ok(Bounds::today(2)));
        assert_eq!(parse("", false), Ok(Bounds::today(2)));
        assert_eq!(rule::Given::default().take("--cap", "8000"), Ok(false));
        assert_eq!(Flags::default().read(10), Ok((None, Bounds::today(1))));
        let gate = "--seq-alpha 0.05 --seq-beta 0.03 --seq-start 20 --seq-cap 200 \
                    --seq-bounds trunc --seq-accept-at 2.879 --seq-cut-at 0.5";
        let b = parse(gate, true).unwrap();
        let want = trunc(0.05, 0.03, 1, 200, 2.879, 0.5);
        assert_eq!(b, Bounds { tried: 2, ..want });
        // A stated default is stated: the document then carries it.
        assert!(parse("--seq-start 10", true).unwrap().stated);
        // A setting needs --seq.
        assert!(parse("--seq-alpha 0.05", false).is_err());
        for bad in [
            "--seq-bounds trunc --seq-accept-at 3 --seq-cut-at 0.5",
            "--seq-accept-at 3",
            "--seq-start 30 --seq-cap 20",
            "--seq-cap 400 --seq-bounds trunc --seq-accept-at 3 --seq-cut-at 0.5",
            "--seq-cap 200 --seq-bounds trunc --seq-accept-at 3 --seq-cut-at -4",
        ] {
            assert!(parse(bad, true).is_err(), "{bad}");
        }
        for bad in [
            "--seq-alpha 0",
            "--seq-beta 1",
            "--seq-start 0",
            "--seq-cap x",
            "--seq-bounds tri",
            "--seq-cut-at nan",
            "--tried 0",
        ] {
            assert!(parse(bad, true).is_err(), "{bad}");
        }
    }

    /// The `s25` calibration set's blocks by rotations won (0 to 4), seeds
    /// 2401..2700 (design.md section 1.1; `rule/sim/sim.py`'s `base`).
    const S25: [f64; 5] = [69.0, 184.0, 45.0, 2.0, 0.0];

    /// The simulation's shape at true mean `mu`: half a pseudo-count on each
    /// point, tilted exponentially by bisection (`sim3.py`'s `sim2_tilt`).
    fn tilted(counts: [f64; 5], mu: f64) -> [f64; 5] {
        let total: f64 = counts.iter().sum::<f64>() + 2.5;
        let base = counts.map(|c| (c + 0.5) / total);
        let at = |th: f64| {
            let w: [f64; 5] = core::array::from_fn(|i| base[i] * (th * i as f64 / 4.0).exp());
            let sum: f64 = w.iter().sum();
            w.map(|x| x / sum)
        };
        let (mut lo, mut hi) = (-80.0, 80.0);
        for _ in 0..200 {
            let th = (lo + hi) / 2.0;
            let q = at(th);
            let mean: f64 = q.iter().enumerate().map(|(i, p)| p * i as f64 / 4.0).sum();
            if mean < mu {
                lo = th;
            } else {
                hi = th;
            }
        }
        at((lo + hi) / 2.0)
    }

    /// xorshift64*: a fixed stream, the same on every machine.
    struct Rng(u64);

    impl Rng {
        /// A uniform draw in [0, 1).
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// The share of `runs` reads under `b` that accept, drawing blocks from
    /// the five-point distribution `q`. Each run draws its cap's blocks and
    /// is read once: the read looks only at prefixes, so it stops where a
    /// block-by-block schedule would.
    fn pass_rate(q: [f64; 5], b: &Bounds, runs: usize, rng: &mut Rng) -> f64 {
        let cap = b.cap.unwrap_or(300);
        let mut passed = 0usize;
        let mut blocks = vec![0.0; cap];
        for _ in 0..runs {
            for x in &mut blocks {
                let u = rng.next();
                let mut acc = 0.0;
                let k = q.iter().position(|p| {
                    acc += p;
                    u < acc
                });
                *x = k.unwrap_or(4) as f64 / 4.0;
            }
            passed += usize::from(walk(&blocks, 0.25, 0.05, b).verdict == Verdict::Accept);
        }
        passed as f64 / runs as f64
    }

    /// The operating characteristic of a fitted read agrees with the
    /// simulation's: 4,000 runs a point on the `s25` shape at 0.25 and 0.30,
    /// against `rule/sim/s3-calib-*.json`'s cap-200 `trunc` rows for `s25`
    /// (40,000 runs a point there). A pass rate is held within four standard
    /// errors of the simulation's, the false pass to the read's target plus
    /// three, and the power to section 3.7's least over the shapes less 0.02.
    #[test]
    fn fitted_reads_pass_as_the_simulation_says() {
        let (h0, h1) = (tilted(S25, 0.25), tilted(S25, 0.30));
        let gate = trunc(0.05, 0.03, 1, 200, 2.879, 0.5);
        let confirm = trunc(0.025, 0.07, 1, 200, 3.671, 0.75);
        // (bounds, target, sim P(pass) at H0 and H1, least power over the shapes)
        let reads = [
            (gate, 0.05, 0.047_75, 0.933_025, 0.928),
            (confirm, 0.025, 0.022_15, 0.892_925, 0.885),
        ];
        let runs = 4_000;
        let mut rng = Rng(0x2026_1206);
        for (b, target, sim0, sim1, least) in reads {
            let p0 = pass_rate(h0, &b, runs, &mut rng);
            let p1 = pass_rate(h1, &b, runs, &mut rng);
            let se = |p: f64| (p * (1.0 - p) / runs as f64).sqrt();
            let agree = (p0 - sim0).abs() <= 4.0 * se(sim0) && (p1 - sim1).abs() <= 4.0 * se(sim1);
            let holds = p0 <= target + 3.0 * se(target) && p1 >= least - 0.02;
            assert!(
                agree && holds,
                "{p0} and {p1} against {sim0} and {sim1}: {b:?}"
            );
        }
    }
}
