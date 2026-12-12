//! What one played game is worth to one seat, and the interval over seeds.
//!
//! Two scores, both read off the game's end state and never off the arms:
//! the win share (CR 104.2a for a win or a split win, CR 104.4a for a draw,
//! the cap rule of the harness for a game still running) and the place, by
//! tiers, so the four places of a game always sum to 10.
//!
//! A block is one seed: the mean of the candidate's four rotation games,
//! stalled games excluded, so the interval is already clustered by seed. Two
//! intervals are kept side by side (LEAF-5): `lo..hi` is `mean +- 1.96 * sd /
//! sqrt(n)` with the sample standard deviation over the `n` blocks, the one
//! every earlier report printed and the owner's rule reads; `t_lo..t_hi`
//! replaces 1.96 with Student's t for `n - 1` degrees of freedom
//! ([`t975`]), which is what a 95% interval over few blocks needs (2.262 at
//! ten blocks). [`detectable`] is the smallest mean whose t interval would
//! clear the null at this spread and this many blocks. Report only: no arm
//! is chosen by any of it.

use crate::pair::game::{N, Played};

/// Every seat of this layout, as a bit mask.
pub const ALL: u8 = ((1u16 << N) - 1) as u8;

/// The seats `p`'s game seated, as a bit mask (`ALL` at four seats).
fn all(p: &Played) -> u8 {
    ALL & (((1u16 << p.seats.min(N)) - 1) as u8)
}

/// The win share and place a pairing that says nothing gives at `seats`
/// seats: `1/seats` and `(seats + 1) / 2` (0.25 and 2.5 at four, 0.5 and 1.5
/// at two).
pub fn nulls(seats: usize) -> (f64, f64) {
    (1.0 / seats as f64, (seats as f64 + 1.0) / 2.0)
}

/// The seats of `mask`, in seat order.
fn seats(mask: u8) -> Vec<usize> {
    (0..N).filter(|&s| mask & (1 << s) != 0).collect()
}

/// Each seat's win share in `p`:
///
/// - a sole winner scores 1, and `1/k` each for `k` winners (CR 104.2a);
/// - a draw scores `1/k` to each of `k` live seats (CR 104.4a), and so does a
///   game still running at the cap;
/// - a seat that left scores 0.
///
/// A draw in which every seat left splits among all of them: the game is a
/// draw, so no seat scores 0 for it.
pub fn shares(p: &Played) -> [f64; N] {
    let live = all(p) & !p.left;
    let winners = p.winners & live;
    // A capped game is a draw among the live seats; so is a game over with no
    // winner.
    let side = if p.over && winners != 0 {
        winners
    } else {
        live
    };
    let k = f64::from(side.count_ones());
    let mut out = [0.0f64; N];
    if k == 0.0 {
        for v in &mut out[..p.seats] {
            *v = 1.0 / (p.seats as f64);
        }
        return out;
    }
    for (s, v) in out.iter_mut().enumerate() {
        if side & (1 << s) != 0 {
            *v = 1.0 / k;
        }
    }
    out
}

/// Each seat's place in `p`, 1 is best, ties shared:
///
/// 1. the winners, first;
/// 2. then seats still live in a draw or a capped game;
/// 3. then seats that left, later leavers placed better (the decision count
///    at which the seat's `left` bit first appeared; seats that left at the
///    same decision tie).
///
/// Tied seats share the average of the places they occupy, so a game's four
/// places sum to 10 whatever the tiering.
pub fn places(p: &Played) -> [f64; N] {
    let mask = all(p);
    let live = mask & !p.left;
    // `winners` is valid only while the game is over (13-seat-header), so a
    // capped game has its live seats as its top tier: a draw.
    let winners = if p.over { p.winners & live } else { 0 };
    let mut tiers: Vec<Vec<usize>> = Vec::with_capacity(N);
    let top = seats(winners);
    if !top.is_empty() {
        tiers.push(top);
    }
    let mid = seats(live & !winners);
    if !mid.is_empty() {
        tiers.push(mid);
    }
    // Later leavers place better; a seat with no recorded ordinal (which a
    // finished game never has) places behind every seat that has one.
    let mut gone = seats(p.left & mask);
    let at = |s: usize| p.left_at[s].unwrap_or(0);
    gone.sort_by(|&a, &b| at(b).cmp(&at(a)).then(a.cmp(&b)));
    let mut run: Vec<usize> = Vec::new();
    for s in gone {
        if run.last().is_some_and(|&prev| at(prev) != at(s)) {
            tiers.push(core::mem::take(&mut run));
        }
        run.push(s);
    }
    if !run.is_empty() {
        tiers.push(run);
    }
    let mut place = [0.0f64; N];
    let mut pos = 1usize;
    for tier in tiers {
        let m = tier.len();
        let at = pos as f64 + (m as f64 - 1.0) / 2.0;
        for s in tier {
            place[s] = at;
        }
        pos += m;
    }
    place
}

/// One seed's block: the mean of the candidate's rotation games that were
/// not stalled, or `None` when every rotation stalled.
pub fn block(games: &[Option<f64>]) -> Option<f64> {
    let mut n = 0u32;
    let mut sum = 0.0;
    for v in games.iter().flatten() {
        sum += v;
        n += 1;
    }
    (n > 0).then(|| sum / f64::from(n))
}

/// One seed's block under the stall policy: with `drop_seed` a seed with
/// any stalled rotation gives no block, all four rotations dropped (the rule
/// design's section 3.8); otherwise [`block`].
pub fn block_of(games: &[Option<f64>], drop_seed: bool) -> Option<f64> {
    if drop_seed && games.iter().any(Option::is_none) {
        return None;
    }
    block(games)
}

/// The blocks of a series by seed played, dropped seeds left out.
pub fn flat(series: &[Option<f64>]) -> Vec<f64> {
    series.iter().flatten().copied().collect()
}

/// The seeds with a stalled game, each once, in seed order.
pub fn dropped(stalled: impl Iterator<Item = u64>) -> Vec<u64> {
    let mut seeds: Vec<u64> = stalled.collect();
    seeds.dedup();
    seeds
}

/// A mean with its 95% interval, beside the null value it is read against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// The mean over the blocks; `None` when there were none.
    pub mean: Option<f64>,
    /// The low end of the 95% interval.
    pub lo: Option<f64>,
    /// The high end.
    pub hi: Option<f64>,
    /// The value a pairing that says nothing would give (0.25 and 2.5).
    pub null: f64,
    /// The blocks the estimate is over.
    pub n: usize,
    /// The sample standard deviation of a block; 0 below two blocks.
    pub sd: f64,
    /// The low end of the 95% interval by Student's t ([`t975`]).
    pub t_lo: Option<f64>,
    /// Its high end.
    pub t_hi: Option<f64>,
}

/// Student's t at 0.975 for `df` degrees of freedom: the table to 30, then
/// the Cornish-Fisher expansion about the normal quantile (within 0.0005 of
/// the table from 31 on). `df = 0` has no interval and answers infinity.
pub fn t975(df: usize) -> f64 {
    const TABLE: [f64; 30] = [
        12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160,
        2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056,
        2.052, 2.048, 2.045, 2.042,
    ];
    match df {
        0 => f64::INFINITY,
        1..=30 => TABLE[df - 1],
        _ => {
            let z = 1.959_964f64;
            let d = df as f64;
            let (z3, z5) = (z * z * z, z * z * z * z * z);
            z + (z3 + z) / (4.0 * d) + (5.0 * z5 + 16.0 * z3 + 3.0 * z) / (96.0 * d * d)
        }
    }
}

/// The smallest mean whose t interval's low end clears `null` with block
/// spread `sd` over `n` blocks: `null + t975(n - 1) * sd / sqrt(n)`. `None`
/// below two blocks, where there is no spread to read.
pub fn detectable(sd: f64, n: usize, null: f64) -> Option<f64> {
    (n >= 2).then(|| null + t975(n - 1) * sd / (n as f64).sqrt())
}

/// [`Estimate`] over `blocks`: `mean +- 1.96 * sd / sqrt(n)` and the same
/// with [`t975`], the sample standard deviation. One block gives a zero-width
/// `lo..hi` and no t interval, none give `None`.
pub fn estimate(blocks: &[f64], null: f64) -> Estimate {
    let n = blocks.len();
    if n == 0 {
        return Estimate {
            mean: None,
            lo: None,
            hi: None,
            null,
            n: 0,
            sd: 0.0,
            t_lo: None,
            t_hi: None,
        };
    }
    let count = n as f64;
    let mean = blocks.iter().sum::<f64>() / count;
    let sd = if n < 2 {
        0.0
    } else {
        let ss: f64 = blocks.iter().map(|x| (x - mean) * (x - mean)).sum();
        (ss / (count - 1.0)).sqrt()
    };
    let half = 1.96 * sd / count.sqrt();
    let t_half = (n >= 2).then(|| t975(n - 1) * sd / count.sqrt());
    Estimate {
        mean: Some(mean),
        lo: Some(mean - half),
        hi: Some(mean + half),
        null,
        n,
        sd,
        t_lo: t_half.map(|h| mean - h),
        t_hi: t_half.map(|h| mean + h),
    }
}

/// Whether `e`'s interval lies wholly on one side of its null value, and
/// which side: `Some(true)` above, `Some(false)` below, `None` when it
/// straddles the null or there is no interval.
pub fn sides(e: &Estimate) -> Option<bool> {
    let (lo, hi) = (e.lo?, e.hi?);
    if lo > e.null {
        Some(true)
    } else if hi < e.null {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R1b: under drop-seed one stalled rotation drops the seed's whole
    /// block, all four rotations; under drop-game the other three are kept.
    #[test]
    fn drop_seed_drops_all_four_rotations() {
        let one_stalled = [Some(1.0), None, Some(0.0), Some(0.5)];
        assert_eq!(block_of(&one_stalled, false), Some(0.5));
        assert_eq!(block_of(&one_stalled, true), None);
        let none_stalled = [Some(1.0), Some(0.0), Some(0.0), Some(0.0)];
        assert_eq!(block_of(&none_stalled, true), Some(0.25));
        assert_eq!(block_of(&[None; 4], false), None);
        assert_eq!(dropped([3, 3, 5, 9, 9].into_iter()), [3, 5, 9]);
        assert_eq!(flat(&[Some(0.5), None, Some(0.25)]), [0.5, 0.25]);
    }

    fn game(over: bool, capped: bool, winners: u8, left: u8, at: [Option<u64>; N]) -> Played {
        Played {
            decisions: 100,
            over,
            capped,
            winners,
            left,
            left_at: at,
            seats: N,
        }
    }

    #[test]
    fn tied_winners_share_the_average_place() {
        let p = game(true, false, 0b0011, 0b1100, [None, None, Some(4), Some(9)]);
        assert_eq!(places(&p), [1.5, 1.5, 4.0, 3.0]);
        assert_eq!(places(&p).iter().sum::<f64>(), 10.0);
    }

    #[test]
    fn a_draw_gives_the_live_seats_the_middle_tier() {
        let p = game(true, false, 0, 0b1000, [None, None, None, Some(7)]);
        assert_eq!(places(&p), [2.0, 2.0, 2.0, 4.0]);
        assert_eq!(places(&p).iter().sum::<f64>(), 10.0);
    }

    #[test]
    fn later_leavers_place_better_and_ties_share() {
        let p = game(
            true,
            false,
            0b1000,
            0b0111,
            [Some(3), Some(9), Some(9), None],
        );
        // Seat 3 won; seats 1 and 2 left last together; seat 0 left first.
        assert_eq!(places(&p), [4.0, 2.5, 2.5, 1.0]);
        assert_eq!(places(&p).iter().sum::<f64>(), 10.0);
    }

    #[test]
    fn a_capped_game_places_like_a_draw() {
        let p = game(false, true, 0, 0b0010, [None, Some(50), None, None]);
        assert_eq!(places(&p), [2.0, 4.0, 2.0, 2.0]);
        assert_eq!(places(&p).iter().sum::<f64>(), 10.0);
    }

    #[test]
    fn a_draw_splits_the_win_share_among_the_live_seats() {
        let p = game(true, false, 0, 0b1000, [None, None, None, Some(7)]);
        let s = shares(&p);
        assert_eq!(s, [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0]);
        assert_eq!(s[0], s[1]);
    }

    #[test]
    fn a_capped_game_splits_among_the_live_seats() {
        let p = game(false, true, 0, 0b0010, [None, Some(50), None, None]);
        let s = shares(&p);
        assert_eq!(s, [1.0 / 3.0, 0.0, 1.0 / 3.0, 1.0 / 3.0]);
    }

    #[test]
    fn a_sole_winner_takes_one_and_a_split_win_halves() {
        let sole = game(
            true,
            false,
            0b0100,
            0b1011,
            [Some(1), Some(2), None, Some(3)],
        );
        assert_eq!(shares(&sole), [0.0, 0.0, 1.0, 0.0]);
        let two = game(true, false, 0b0101, 0b1010, [None, Some(2), None, Some(3)]);
        assert_eq!(shares(&two), [0.5, 0.0, 0.5, 0.0]);
    }

    #[test]
    fn a_draw_with_every_seat_gone_splits_among_all() {
        let p = game(true, false, 0, 0b1111, [Some(1), Some(2), Some(3), Some(4)]);
        assert_eq!(shares(&p), [0.25; N]);
    }

    #[test]
    fn a_block_is_the_mean_of_its_unstalled_rotations() {
        assert_eq!(
            block(&[Some(1.0), Some(0.0), Some(0.5), Some(0.0)]),
            Some(0.375)
        );
        assert_eq!(block(&[None, Some(1.0), None, Some(0.0)]), Some(0.5));
        assert_eq!(block(&[None, None, None, None]), None);
    }

    #[test]
    fn the_interval_is_one_point_nine_six_standard_errors() {
        // Two blocks, 0 and 0.5: mean 0.25, sample sd sqrt(0.125), and
        // 1.96 * sqrt(0.125) / sqrt(2) = 1.96 * 0.25 = 0.49.
        let e = estimate(&[0.0, 0.5], 0.25);
        assert_eq!(e.mean, Some(0.25));
        assert!((e.lo.unwrap() - (-0.24)).abs() < 1e-12, "{e:?}");
        assert!((e.hi.unwrap() - 0.74).abs() < 1e-12, "{e:?}");
        assert_eq!(e.null, 0.25);
        assert_eq!(sides(&e), None);
    }

    #[test]
    fn four_equal_blocks_have_no_width() {
        let e = estimate(&[0.25, 0.25, 0.25, 0.25], 0.25);
        assert_eq!(e.mean, Some(0.25));
        assert_eq!(e.lo, Some(0.25));
        assert_eq!(e.hi, Some(0.25));
        assert_eq!(sides(&e), None);
    }

    #[test]
    fn an_interval_clear_of_the_null_says_which_side() {
        let above = estimate(&[0.5, 0.5, 0.5], 0.25);
        assert_eq!(sides(&above), Some(true));
        let below = estimate(&[0.0, 0.0, 0.1], 0.25);
        assert_eq!(sides(&below), Some(false));
    }

    #[test]
    fn t_quantile_975() {
        // The table's own values, and the expansion against the table.
        for (df, want) in [(1, 12.706), (9, 2.262), (30, 2.042)] {
            assert_eq!(t975(df), want, "df {df}");
        }
        for (df, want) in [(49, 2.010), (99, 1.984), (199, 1.972)] {
            assert!((t975(df) - want).abs() < 0.0006, "df {df}: {}", t975(df));
        }
        assert!(t975(31) < t975(30) && t975(1_000_000) > 1.9599);
        assert!(t975(0).is_infinite());
    }

    #[test]
    fn the_t_interval_is_wider_at_few_blocks() {
        // Ten blocks alternating 0 and 0.5: mean 0.25, sd sqrt(0.625 / 9).
        let b = [0.0, 0.5, 0.0, 0.5, 0.0, 0.5, 0.0, 0.5, 0.0, 0.5];
        let e = estimate(&b, 0.25);
        let sd = (0.625f64 / 9.0).sqrt();
        assert_eq!(e.n, 10);
        assert!((e.sd - sd).abs() < 1e-12);
        let half = 2.262 * sd / 10f64.sqrt();
        assert!((e.t_lo.unwrap() - (0.25 - half)).abs() < 1e-12, "{e:?}");
        assert!((e.t_hi.unwrap() - (0.25 + half)).abs() < 1e-12, "{e:?}");
        assert!(e.t_lo < e.lo && e.t_hi > e.hi, "t is the wider one");
        // One block: a zero-width normal interval and no t interval.
        let one = estimate(&[0.5], 0.25);
        assert_eq!((one.lo, one.t_lo, one.n), (Some(0.5), None, 1));
    }

    #[test]
    fn detectable_is_the_null_plus_one_t_half_width() {
        // Block sd 0.142 over 50 blocks: 0.25 + 2.010 * 0.142 / sqrt(50).
        let d = detectable(0.142, 50, 0.25).unwrap();
        assert!((d - 0.290).abs() < 0.0005, "{d}");
        let d = detectable(0.262, 50, 0.25).unwrap();
        assert!((d - 0.324).abs() < 0.0010, "{d}");
        assert_eq!(detectable(0.2, 1, 0.25), None);
        assert_eq!(detectable(0.0, 10, 0.25), Some(0.25));
    }

    #[test]
    fn no_blocks_have_no_mean() {
        let e = estimate(&[], 2.5);
        assert_eq!(e.mean, None);
        assert_eq!(e.lo, None);
        assert_eq!(sides(&e), None);
    }
}
