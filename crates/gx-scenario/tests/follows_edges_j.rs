//! Edge-mutant and real-Oracle-definition coverage for CR 702.1d, 702.2c,
//! 702.2d, 702.11f, 702.11g, 702.15b and 702.15d (issue #3481, PR 10).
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
        scenario: "scenarios/702/a-real-flying-damage-sweep-hits-a-printed-and-a-granted-flier.scn",
        mutant: "KeywordFilterPrintedOnly",
        dies_on: "zone @granted graveyard",
    },
    Edge {
        scenario: "scenarios/702/a-real-deathtouch-source-in-a-graveyard-destroys-the-creature-it-damages.scn",
        mutant: "DeathtouchNeedsABattlefieldSource",
        dies_on: "zone @giant graveyard",
    },
    Edge {
        scenario: "scenarios/702/a-real-trample-deathtouch-attacker-assigns-one-to-each-blocker.scn",
        mutant: "DeathtouchTrampleNeedsToughness",
        dies_on: "life p2 19",
    },
    Edge {
        scenario: "scenarios/702/a-real-hexproof-from-two-qualities-blocks-each-of-them.scn",
        mutant: "HexproofFromFirstQualityOnly",
        dies_on: "not-castable @aura",
    },
    Edge {
        scenario: "scenarios/702/a-real-hexproof-from-each-colour-blocks-a-spell-of-any-colour.scn",
        mutant: "HexproofFromLastColourOnly",
        dies_on: "not-castable @black",
    },
    Edge {
        scenario: "scenarios/702/a-real-lifelink-source-in-a-graveyard-still-gains-life.scn",
        mutant: "LifelinkNeedsABattlefieldSource",
        dies_on: "life p1 23",
    },
    Edge {
        scenario: "scenarios/702/a-real-lifelink-attacker-gains-all-the-damage-it-deals-to-a-smaller-blocker.scn",
        mutant: "LifelinkGainCappedByToughness",
        dies_on: "life p1 22",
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
