//! The division planner reads a run word's picks as well as a spell's places
//! (CR 601.2c, 601.2d): an invented divided spell of nine picks.

use super::{MAX_ENTRIES, live_entries, spread};
use gx_state::event::stack_word::UNCHOSEN;

/// A targets run of one never-chosen place and `n - 1` picks after it.
fn run_of(picks: &[u32]) -> ([u32; MAX_ENTRIES], usize) {
    let mut t = [UNCHOSEN; MAX_ENTRIES];
    for (i, &p) in picks.iter().enumerate() {
        t[1 + i] = p;
    }
    (t, 1 + picks.len())
}

#[test]
fn run_word_picks_are_the_live_entries() {
    let picks: Vec<u32> = (100..109).collect();
    let (t, n) = run_of(&picks);
    // The place at entry 0 is never chosen; the run starts at entry 1.
    let live = live_entries(&t, n, 1, Some(1));
    assert_eq!(live, (1..10).collect::<Vec<_>>());
    // An unchosen pick takes no share.
    let mut t2 = t;
    t2[4] = UNCHOSEN;
    assert_eq!(live_entries(&t2, n, 1, Some(1)).len(), 8);
}

#[test]
fn nine_picks_share_an_amount_of_twelve() {
    let picks: Vec<u32> = (100..109).collect();
    let (t, n) = run_of(&picks);
    let live = live_entries(&t, n, 1, Some(1));
    // Three points above the floor, all to the last pick, then to the first.
    let order = [9, 9, 1];
    let shares = spread(&live, 3, |k| Some(order[k])).expect("plan");
    assert_eq!(shares[0], 0, "the unchosen place takes nothing");
    assert_eq!(shares[1], 2);
    assert_eq!(shares[9], 3);
    assert!((2..9).all(|e| shares[e] == 1));
    assert_eq!(shares.iter().sum::<u16>(), 12);
}

#[test]
fn places_path_is_unchanged() {
    let mut t = [UNCHOSEN; MAX_ENTRIES];
    t[0] = 7;
    t[2] = 8;
    // A chosen pick past the places is ignored without a run word.
    t[5] = 9;
    assert_eq!(live_entries(&t, 6, 3, None), vec![0, 2]);
    let shares = spread(&[0, 2], 2, |k| Some([2, 0][k])).expect("plan");
    assert_eq!((shares[0], shares[2]), (2, 2));
}

#[test]
fn a_stopped_pose_stops_the_plan() {
    assert!(spread(&[0, 1], 1, |_| None).is_none());
}
