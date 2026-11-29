//! Every bench runs once under the checking allocator: its measured body
//! allocates nothing (14 "Allocator in tests and benches"; D2), and its
//! work count says it did what it names. A `waiting` bench still fails at
//! the step its `waiting` text names, so it is noticed when it starts to
//! pass (14 "Scenarios": the transition bench under the checking allocator).

gx_alloc::install!();

use gx_bench::suite;

#[test]
fn every_bench_runs_with_zero_allocations() {
    for b in suite::all() {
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

/// The checks behind each work count: no transition run restarts its game
/// at the driver's large count, each cast resolves, the wipe asks for
/// placement, each draw meets one choice, and the search tries every action.
#[test]
fn each_bench_does_its_work() {
    let work = |name: &str, seats: u8, n: u64| {
        let b = suite::find(name, seats).unwrap();
        (b.run)(n).unwrap().work
    };
    for seats in [4, 8] {
        assert_eq!(
            work("transition", seats, 10_000),
            0,
            "a game ended inside the run"
        );
        assert_eq!(work("cast_resolve", seats, 2), 2);
        assert!(work("trigger_wipe", seats, 1) >= u64::from(seats));
        assert_eq!(work("replace_choice", seats, 3), 3, "one choice per draw");
        assert_eq!(work("search_mark", seats, 9), 9);
        assert_eq!(work("search_fork", seats, 9), 9);
        assert!(work("legal", seats, 1) > 1, "casts are listed");
    }
    let fork = suite::find("fork", 4).unwrap();
    assert_eq!(
        (fork.run)(1).unwrap().bytes,
        gx_bench::transition::n4::FORK_BYTES
    );
}
