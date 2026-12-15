//! Edge-mutant and real-Oracle-definition coverage for CR 702.90b, 702.111b,
//! 702.124b, 702.124e, 702.155 and 702.181 (issue #3481, PR 13).
//!
//! Each id has a scenario backed by real Oracle definitions
//! (`def "..." oracle <id>`) that passes on the real engine, and a scoped edge
//! mutant whose name is not a whole-rule switch-off (`!run::switch_off`) that
//! kills it on an `[expect]` fact, at the named line.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{dsl, ledger, run};

/// One edge mutant: its scenario, the mutant, and the `[expect]` line it must
/// die on (the line's text).
struct Edge {
    scenario: &'static str,
    mutant: &'static str,
    dies_on: &'static str,
    /// Which occurrence (0-based) of `dies_on` is the line.
    nth: usize,
}

const EDGES: &[Edge] = &[
    Edge {
        scenario: "scenarios/702/a-real-infect-creature-gives-a-player-poison-and-no-life-loss.scn",
        mutant: "InfectPlayerAlsoLosesLife",
        nth: 0,
        dies_on: "life p2 20",
    },
    Edge {
        scenario: "scenarios/702/a-real-menace-attacker-is-owed-its-second-blocker.scn",
        mutant: "MenaceSecondBlockerNotOwed",
        nth: 0,
        dies_on: "done-not-offered",
    },
    Edge {
        scenario: "scenarios/702/a-real-read-ahead-saga-chosen-at-chapter-two-skips-chapter-one.scn",
        mutant: "ReadAheadEntersWithOne",
        nth: 0,
        dies_on: "now-counter @saga lore 2",
    },
    Edge {
        scenario: "scenarios/702/two-real-partner-commanders-make-a-legal-hundred-card-deck.scn",
        mutant: "PartnerSecondNotCounted",
        nth: 0,
        dies_on: "deck p1 legal",
    },
    Edge {
        scenario: "scenarios/702/a-lieutenant-sees-either-of-two-real-commanders.scn",
        mutant: "LieutenantFirstCommanderOnly",
        nth: 0,
        dies_on: "power @kraken 7",
    },
    Edge {
        scenario: "scenarios/702/a-real-mobilize-creature-makes-attacking-warriors-that-leave-at-the-end-step.scn",
        mutant: "MobilizeOneWarrior",
        nth: 1,
        dies_on: "decision p1 choose",
    },
];

/// The 1-based line of the `nth` line of `text` that is exactly `want`.
fn line_of(text: &str, want: &str, nth: usize) -> u32 {
    let at = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.trim() == want)
        .nth(nth)
        .unwrap_or_else(|| panic!("no line {want:?}"));
    at.0 as u32 + 1
}

fn fail_line(outcome: &run::Outcome) -> u32 {
    match outcome {
        run::Outcome::Fail(ps) => ps.first().map_or(0, |p| p.line),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn each_edge_scenario_passes_on_a_real_definition_and_dies_on_its_edge_only() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    for e in EDGES {
        let path = root.join(e.scenario);
        let text = std::fs::read_to_string(&path).expect("scenario readable");
        let sc = dsl::parse(&text).expect("scenario parses");
        assert!(
            sc.defs.iter().any(|d| d.item.oracle.is_some()),
            "{} must carry a real Oracle definition",
            e.scenario
        );
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{} passes", e.scenario);
        assert!(
            !run::switch_off(e.mutant),
            "{} must not be a switch-off",
            e.mutant
        );
        let m = Mutation::by_name(e.mutant).unwrap_or_else(|| panic!("{} registered", e.mutant));
        let (bad, why) =
            run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(
            why,
            Some(run::Failure::Expectation),
            "{} must kill {} on an expectation: {:?}",
            e.mutant,
            e.scenario,
            bad.outcome
        );
        let edge = fail_line(&bad.outcome);
        assert_eq!(
            edge,
            line_of(&text, e.dies_on, e.nth),
            "{} must die on `{}` of {}",
            e.mutant,
            e.dies_on,
            e.scenario
        );
    }
}
