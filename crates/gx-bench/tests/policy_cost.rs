//! Policy-cost bench rows (`gx-bench::policy_cost`): every baseline paired with
//! its `Replay` twin plays the exact same four-seat Commander game (equal
//! decision counts, equal end-state blob hash, zero allocations) and is
//! registered report-only outside `suite::all()`.

gx_alloc::install!();

use gx_bench::{policy_cost, suite};
use gx_policy::{Baseline, First, Fixed, Heuristic, Random};

const EXPECTED: &[&str] = &[
    "policy_first",
    "policy_first_replay",
    "policy_random",
    "policy_random_replay",
    "policy_fixed",
    "policy_fixed_replay",
    "policy_heuristic",
    "policy_heuristic_replay",
];

#[test]
fn suite_registers_report_only_policy_cost_rows() {
    let names: Vec<&str> = suite::policy_cost().map(|b| b.name).collect();
    assert_eq!(names, EXPECTED);
    for b in suite::policy_cost() {
        assert_eq!(b.seats, 4, "{} seats", b.name);
        assert_eq!(b.per, 1, "{} per", b.name);
        assert!(b.waiting.is_empty(), "{} waiting", b.name);
        assert!(
            suite::find(b.name, b.seats).is_some(),
            "{} not reachable via suite::find",
            b.name
        );
        assert!(
            suite::all().all(|a| a.name != b.name),
            "{} must be report-only outside suite::all",
            b.name
        );
    }
}

#[test]
fn policy_and_replay_rows_play_identical_games_with_zero_allocations() {
    let cases = [
        ("first", Baseline::First(First)),
        ("random", Baseline::Random(Random)),
        ("fixed", Baseline::Fixed(Fixed::plain())),
        ("heuristic", Baseline::Heuristic(Heuristic::new())),
    ];
    for (name, pol) in cases {
        let Some(check) =
            policy_cost::verify(pol).unwrap_or_else(|e| panic!("verify {name}: {e:?}"))
        else {
            println!("policy_cost ({name}): SKIP: {}", gx_front::ogram::ABSENT);
            return;
        };
        assert!(check.policy_decisions > 0, "{name}: zero decisions");
        assert_eq!(
            check.policy_decisions, check.replay_decisions,
            "{name}: decision count mismatch"
        );
        assert_eq!(
            check.policy_hash, check.replay_hash,
            "{name}: end-state hash mismatch"
        );
        assert_eq!(check.policy_allocs, 0, "{name}: policy run allocated");
        assert_eq!(check.replay_allocs, 0, "{name}: replay run allocated");

        let pol_row = suite::find(&format!("policy_{name}"), 4).expect("policy row");
        let rep_row = suite::find(&format!("policy_{name}_replay"), 4).expect("replay row");
        let pr = (pol_row.run)(1).unwrap_or_else(|e| panic!("policy_{name}: {e:?}"));
        let rr = (rep_row.run)(1).unwrap_or_else(|e| panic!("policy_{name}_replay: {e:?}"));
        assert_eq!(pr.allocs, 0, "policy_{name} allocated");
        assert_eq!(rr.allocs, 0, "policy_{name}_replay allocated");
        assert_eq!(
            pr.work, check.policy_decisions,
            "policy_{name} work mismatch"
        );
        assert_eq!(
            rr.work, check.replay_decisions,
            "policy_{name}_replay work mismatch"
        );
    }
}
