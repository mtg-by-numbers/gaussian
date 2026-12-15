//! Edge-mutant and real-Oracle-definition coverage for CR 702.29a, 702.61,
//! 702.80a, 702.83, 702.84 and 702.90c (issue #3481, PR 12).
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
}

const EDGES: &[Edge] = &[
    Edge {
        scenario: "scenarios/702/a-real-cycling-card-is-offered-with-a-spell-on-the-stack.scn",
        mutant: "CyclingNeedsEmptyStack",
        dies_on: "offered activate @held",
    },
    Edge {
        scenario: "scenarios/702/a-real-split-second-spell-also-binds-its-own-controller.scn",
        mutant: "SplitSecondSparesController",
        dies_on: "not-castable @spark",
    },
    Edge {
        scenario: "scenarios/702/a-real-wither-creature-leaves-the-survivor-counters-and-no-damage.scn",
        mutant: "WitherAlsoMarksDamage",
        dies_on: "zone @elephant battlefield",
    },
    Edge {
        scenario: "scenarios/702/a-real-exalted-creature-is-silent-when-two-creatures-attack.scn",
        mutant: "ExaltedOnTwoAttackers",
        dies_on: "events TriggerPend 0",
    },
    Edge {
        scenario: "scenarios/702/a-real-unearth-card-is-offered-only-at-sorcery-speed.scn",
        mutant: "UnearthAnyTime",
        dies_on: "not-offered activate @ghoul 0",
    },
    Edge {
        scenario: "scenarios/702/a-real-infect-creature-puts-counters-on-a-blocker-and-marks-no-damage.scn",
        mutant: "InfectOneCounter",
        dies_on: "counter @elephant -1/-1 2",
    },
];

/// The 1-based line of the first line of `text` that is exactly `want`.
fn line_of(text: &str, want: &str) -> u32 {
    let at = text
        .lines()
        .enumerate()
        .find(|(_, l)| l.trim() == want)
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
            line_of(&text, e.dies_on),
            "{} must die on `{}` of {}",
            e.mutant,
            e.dies_on,
            e.scenario
        );
    }
}
