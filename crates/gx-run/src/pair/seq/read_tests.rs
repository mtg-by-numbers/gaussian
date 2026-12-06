//! R1b's reads: the place statistic, the compound read, dropped seeds and
//! the worst fill.

use super::*;

/// `n` seeds alternating `lo` and `hi`, every `gap`-th dropped.
fn series(n: usize, lo: f64, hi: f64, gap: usize) -> Vec<Option<f64>> {
    (0..n)
        .map(|i| (i % gap != gap - 1).then_some(if i % 2 == 0 { lo } else { hi }))
        .collect()
}

fn with(f: impl Fn(&mut Bounds)) -> Bounds {
    let mut b = Bounds::today(1);
    f(&mut b);
    b
}

#[test]
fn a_dropped_seed_counts_toward_the_cap_and_not_the_blocks() {
    let seeds = series(40, 0.075, 0.475, 5);
    let b = with(|b| b.cap = Some(20));
    let s = walk_seeds(&seeds, None, 0.25, 0.05, &b);
    assert_eq!((s.verdict, s.blocks), (Verdict::Undecided, 16));
    // Under drop-game the flat blocks are read, as before.
    let flat: Vec<f64> = seeds.iter().flatten().copied().collect();
    assert_eq!(read(&seeds, &seeds, 0.05, &b), walk(&flat, 0.25, 0.05, &b));
    let dropping = with(|b| (b.cap, b.drop_seed) = (Some(20), true));
    assert_eq!(read(&seeds, &seeds, 0.05, &dropping).blocks, 16);
    assert!(dropping.done(&seeds[..20], &seeds[..20], 0.05));
    assert!(!dropping.done(&seeds[..19], &seeds[..19], 0.05));
}

/// The worst fill: an accept must hold with each dropped block read as win
/// share 0 or place 4; a read with no dropped seed is unchanged by it.
#[test]
fn the_worst_fill_reads_a_dropped_block_as_the_worst_value() {
    let fill = |place: bool| with(|b| (b.drop_seed, b.place, b.worst_fill) = (true, place, true));
    let plain = |place: bool| with(|b| (b.drop_seed, b.place) = (true, place));
    // Win share 0.35 a block read, one seed in three dropped: filled with 0
    // the mean is 0.23, under the null.
    let win = series(60, 0.25, 0.45, 3);
    assert_eq!(
        read(&win, &win, 0.05, &plain(false)).verdict,
        Verdict::Accept
    );
    assert_ne!(
        read(&win, &win, 0.05, &fill(false)).verdict,
        Verdict::Accept
    );
    // Place 1.9 a block read: filled with 4 the mean is 2.6, over 2.5.
    let place = series(60, 1.8, 2.0, 3);
    assert_eq!(
        read(&win, &place, 0.15, &plain(true)).verdict,
        Verdict::Accept
    );
    assert_ne!(
        read(&win, &place, 0.15, &fill(true)).verdict,
        Verdict::Accept
    );
    // The dropped blocks written as 4 do not accept either.
    let fours: Vec<Option<f64>> = place.iter().map(|x| Some(x.unwrap_or(4.0))).collect();
    let neg: Vec<Option<f64>> = fours.iter().map(|x| x.map(|v| -v)).collect();
    let by_hand = walk_seeds(&neg, None, -2.5, 0.15, &plain(true));
    assert_ne!(by_hand.verdict, Verdict::Accept);
    // With nothing dropped the fill changes nothing.
    let full = series(60, 0.25, 0.45, 1000);
    let (a, b) = (
        read(&full, &full, 0.05, &fill(false)),
        read(&full, &full, 0.05, &plain(false)),
    );
    assert_eq!((a.verdict, a.blocks, a.llr), (b.verdict, b.blocks, b.llr));
}

/// The compound read: place for a fall, and win share no worse than 0.25
/// less the margin; it rejects at either half's reject and accepts once both
/// have accepted.
#[test]
fn a_place_read_also_holds_win_share() {
    let b = with(|b| (b.place, b.margin) = (true, Some(0.05)));
    let good_place = series(60, 1.8, 2.0, 1000);
    let even = series(60, 0.15, 0.35, 1000);
    let low = series(60, 0.05, 0.25, 1000);
    let s = read(&even, &good_place, 0.15, &b);
    let (p, w) = (
        walk_seeds(
            &good_place.iter().map(|x| x.map(|v| -v)).collect::<Vec<_>>(),
            None,
            -2.5,
            0.15,
            &b,
        ),
        walk_seeds(&even, None, 0.2, 0.05, &b),
    );
    assert_eq!((p.verdict, w.verdict), (Verdict::Accept, Verdict::Accept));
    assert_eq!(
        (s.verdict, s.blocks),
        (Verdict::Accept, p.blocks.max(w.blocks))
    );
    assert_eq!(s.win.map(|h| h.verdict), Some(Verdict::Accept));
    // Buying place by winning less fails.
    let s = read(&low, &good_place, 0.15, &b);
    assert_eq!(s.verdict, Verdict::Reject);
    assert_eq!(s.win.map(|h| h.verdict), Some(Verdict::Reject));
    // Without the margin a place read has no win half.
    let alone = with(|b| b.place = true);
    assert_eq!(read(&low, &good_place, 0.15, &alone).win, None);
    assert_eq!(
        read(&low, &good_place, 0.15, &alone).verdict,
        Verdict::Accept
    );
}
