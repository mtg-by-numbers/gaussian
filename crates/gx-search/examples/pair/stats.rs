//! What one played game is worth to one seat, and the interval over seeds.
//!
//! Two scores, both read off the game's end state and never off the arms:
//! the win share (CR 104.2a for a win or a split win, CR 104.4a for a draw,
//! the cap rule of the harness for a game still running) and the place, by
//! tiers, so the four places of a game always sum to 10.
//!
//! A block is one seed: the mean of the candidate's four rotation games,
//! stalled games excluded. The interval is `mean +- 1.96 * sd / sqrt(n)`
//! with the sample standard deviation over the `n` blocks (report only: no
//! arm is chosen by it).

use crate::game::{N, Played};

/// Every seat of this layout, as a bit mask.
pub const ALL: u8 = ((1u16 << N) - 1) as u8;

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
    let live = ALL & !p.left;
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
        return [1.0 / (N as f64); N];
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
    let live = ALL & !p.left;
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
    let mut gone = seats(p.left);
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
}

/// [`Estimate`] over `blocks`: `mean +- 1.96 * sd / sqrt(n)`, the sample
/// standard deviation. One block gives a zero-width interval, none give
/// `None`.
pub fn estimate(blocks: &[f64], null: f64) -> Estimate {
    let n = blocks.len();
    if n == 0 {
        return Estimate {
            mean: None,
            lo: None,
            hi: None,
            null,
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
    Estimate {
        mean: Some(mean),
        lo: Some(mean - half),
        hi: Some(mean + half),
        null,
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

    fn game(over: bool, capped: bool, winners: u8, left: u8, at: [Option<u64>; N]) -> Played {
        Played {
            decisions: 100,
            over,
            capped,
            winners,
            left,
            left_at: at,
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
    fn no_blocks_have_no_mean() {
        let e = estimate(&[], 2.5);
        assert_eq!(e.mean, None);
        assert_eq!(e.lo, None);
        assert_eq!(sides(&e), None);
    }
}
