//! The scaling benches (docs/bench/scaling.md) run under the checking
//! allocator: each measured body allocates nothing (14 "Allocator in tests
//! and benches"; D2), every point of each sweep axis builds, and the
//! pass-only walk ends no game inside the sweep's large count.

gx_alloc::install!();

use gx_bench::scale_prog::{BASE, Point, ScaleOp};
use gx_bench::suite;
use gx_bench::transition::{n4, n8};

#[test]
fn every_scaling_bench_runs_with_zero_allocations() {
    for b in suite::scaling() {
        let r = (b.run)(3).unwrap_or_else(|e| panic!("{}@{}: {e:?}", b.name, b.seats));
        assert_eq!(r.allocs, 0, "{}@{} allocated", b.name, b.seats);
    }
}

#[test]
fn the_largest_points_build() {
    let big = [
        Point { perms: 40, ..BASE },
        Point {
            effects: 64,
            ..BASE
        },
        Point {
            triggers: 64,
            ..BASE
        },
        Point {
            replacements: 16,
            ..BASE
        },
        Point { yard: 200, ..BASE },
        Point { seats: 2, ..BASE },
    ];
    for p in big {
        for op in ScaleOp::ALL {
            let r = n4::scale_run(op, &p, 2).unwrap_or_else(|e| panic!("{op:?} at {p:?}: {e:?}"));
            assert_eq!(r.allocs, 0, "{op:?} at {p:?} allocated");
        }
    }
    for seats in [6, 8] {
        let p = Point { seats, ..BASE };
        let r = n8::scale_run(ScaleOp::Pass, &p, 2).unwrap();
        assert_eq!(r.allocs, 0);
    }
}

#[test]
fn the_walk_ends_no_game() {
    for seats in [2, 4] {
        let p = Point { seats, ..BASE };
        assert_eq!(n4::scale_run(ScaleOp::Turn, &p, 1000).unwrap().work, 0);
    }
    let p = Point { seats: 8, ..BASE };
    assert_eq!(n8::scale_run(ScaleOp::Turn, &p, 1000).unwrap().work, 0);
}
