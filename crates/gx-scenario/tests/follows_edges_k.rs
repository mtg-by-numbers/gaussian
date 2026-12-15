//! Edge-mutant and real-Oracle-definition coverage for CR 702.18a, 702.25,
//! 702.26m, 702.66, 702.73 and 702.75 (issue #3481, PR 11).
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
        scenario: "scenarios/702/a-real-flanking-attacker-weakens-only-a-blocker-without-flanking.scn",
        mutant: "FlankingHitsFlankingBlocker",
        dies_on: "events TriggerPend 1",
    },
    Edge {
        scenario: "scenarios/702/a-real-shroud-creature-cannot-be-targeted-by-its-controller.scn",
        mutant: "ShroudReadAsHexproof",
        dies_on: "not-castable @slay",
    },
    Edge {
        scenario: "scenarios/702/a-real-delve-spell-exiles-the-casters-graveyard-cards.scn",
        mutant: "DelveFromNextGraveyard",
        dies_on: "offered choose @g1",
    },
    Edge {
        scenario: "scenarios/702/a-real-phasing-creature-stays-in-when-its-untap-step-is-skipped.scn",
        mutant: "PhasingDespiteSkippedUntap",
        dies_on: "phased-in @djinn",
    },
    Edge {
        scenario: "scenarios/702/a-real-hideaway-land-exiles-its-card-face-down.scn",
        mutant: "HideawayExilesFaceUp",
        dies_on: "face-down @vein",
    },
    Edge {
        scenario: "scenarios/702/a-real-changeling-has-every-creature-type-in-hand-and-graveyard.scn",
        mutant: "ChangelingBattlefieldOnly",
        dies_on: "subtype @hand Goblin",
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
