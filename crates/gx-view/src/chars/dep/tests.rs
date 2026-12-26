//! The pick rule over hand-made waits graphs (CR 613.8a, 613.8b).

use super::{MAX_GROUPS, pick};

#[test]
fn pick_prefers_earlier_sink_loop_over_newer_independent() {
    let mut waits = [0u64; MAX_GROUPS];
    waits[0] = 1 << 1;
    waits[1] = 1 << 0;
    // 2 is independent; {0, 1} is a sink loop with earliest index 0 < 2.
    assert_eq!(pick(&waits, 0, 0, 3), Some(0));
    // Once 0 is applied, 1's wait on 0 is closed so 1 is ready before 2.
    assert_eq!(pick(&waits, 0, 1 << 0, 3), Some(1));
}

#[test]
fn pick_waits_when_loop_transitively_depends_on_independent() {
    let mut waits = [0u64; MAX_GROUPS];
    waits[0] = 1 << 1;
    waits[1] = (1 << 0) | (1 << 2);
    // {0, 1} reaches 2 via 1 -> 2, so {0, 1} is not a sink SCC.
    assert_eq!(pick(&waits, 0, 0, 3), Some(2));
    // Once 2 is applied, {0, 1} becomes a sink SCC.
    assert_eq!(pick(&waits, 0, 1 << 2, 3), Some(0));
}

#[test]
fn pick_runs_sink_loop_before_newer_independent_when_earlier_entry_depends_on_loop() {
    let mut waits = [0u64; MAX_GROUPS];
    waits[0] = (1 << 1) | (1 << 2);
    waits[1] = 1 << 2;
    waits[2] = 1 << 1;
    // 0 waits on sink loop {1, 2}; 3 is independent; 1 < 3 so 1 goes first.
    assert_eq!(pick(&waits, 0, 0, 4), Some(1));
}

#[test]
fn pick_defers_sink_loop_when_a_member_waits_on_a_counter() {
    let mut waits = [0u64; MAX_GROUPS];
    waits[0] = 1 << 1;
    waits[1] = 1 << 0;
    // 1 waits on an unapplied counter, so {0, 1} is not a sink SCC yet.
    assert_eq!(pick(&waits, 1 << 1, 0, 2), None);
}
