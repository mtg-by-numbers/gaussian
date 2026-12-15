//! Every bench runs once under the checking allocator: its measured body
//! allocates nothing (14 "Allocator in tests and benches"; D2), and its
//! work count says it did what it names. A `waiting` bench still fails at
//! the step its `waiting` text names, so it is noticed when it starts to
//! pass (14 "Scenarios": the transition bench under the checking allocator).

gx_alloc::install!();

use gx_bench::suite;

/// Every `PARTS`th bench from `part`: the benches are run in parts (one
/// test function each, so Bazel runs them as separate targets).
const PARTS: usize = 9;

fn run_part(part: usize) {
    // The Commander table set plays whole games of heavy decks: `cmdr_set.rs` runs it on one seed.
    let rows = suite::all().filter(|b| !b.name.starts_with("cmdr_"));
    for b in rows.skip(part).step_by(PARTS) {
        let r = (b.run)(3);
        if b.waiting.is_empty() {
            let r = r.unwrap_or_else(|e| panic!("{}@{}: {e:?}", b.name, b.seats));
            assert_eq!(r.allocs, 0, "{}@{} allocated", b.name, b.seats);
        } else {
            assert!(
                r.is_err(),
                "{}@{} is marked waiting but runs",
                b.name,
                b.seats
            );
        }
    }
}

#[test]
fn every_bench_runs_with_zero_allocations_part_0_shard_a() {
    run_part(0);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_1_shard_a() {
    run_part(1);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_2_shard_a() {
    run_part(2);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_3_shard_b() {
    run_part(3);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_4_shard_b() {
    run_part(4);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_5_shard_b() {
    run_part(5);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_6_shard_c() {
    run_part(6);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_7_shard_c() {
    run_part(7);
}

#[test]
fn every_bench_runs_with_zero_allocations_part_8_shard_c() {
    run_part(8);
}

/// The checks behind each work count: no transition run restarts its game
/// at the driver's large count, each cast resolves, the wipe asks for
/// placement, each draw meets one choice, and the search tries every action.
#[test]
fn each_bench_does_its_work() {
    let work = |name: &str, seats: u8, n: u64| {
        let b = suite::find(name, seats).unwrap();
        (b.run)(n).unwrap().work
    };
    for seats in [2, 4, 8] {
        // A two-seat game of 100-card decks ends within 10,000 transitions
        // and restarts from its snapshot (counted: about one copy per game).
        let restarts = work("transition", seats, 10_000);
        if seats == 2 {
            assert!(restarts <= 6, "{restarts} restarts in 10,000 transitions");
        } else {
            assert_eq!(restarts, 0, "a game ended inside the run");
        }
        assert_eq!(work("cast_resolve", seats, 2), 2);
        assert!(work("trigger_wipe", seats, 1) >= u64::from(seats));
        assert_eq!(work("replace_choice", seats, 3), 3, "one choice per draw");
        assert_eq!(work("search_mark", seats, 9), 9);
        assert_eq!(work("search_fork", seats, 9), 9);
        assert!(work("legal", seats, 1) > 1, "casts are listed");
    }
    assert_eq!(work("leave", 4, 3), 3, "one concession per iteration");
    assert!(suite::find("leave", 8).is_none(), "four seats only");
    let fork = suite::find("fork", 4).unwrap();
    assert_eq!(
        (fork.run)(1).unwrap().bytes,
        gx_bench::transition::n4::FORK_BYTES
    );
}

/// The two-seat rows are report-only: in `all()` (so the suite runs them
/// once above) and in no row of the gate list (#3566).
#[test]
fn two_seat_rows_are_report_only() {
    let gate = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/bench/gate-rows.json"
    ))
    .unwrap_or_default();
    let rows: Vec<_> = suite::all().filter(|b| b.seats == 2).collect();
    assert!(rows.len() >= 15, "the two-seat rows are registered");
    for b in rows {
        assert!(b.waiting.is_empty(), "{} needs no deck", b.name);
        assert!(
            !gate.contains(&format!("\"{}@2\"", b.name)),
            "{}@2 is in the gate rows",
            b.name
        );
    }
}
