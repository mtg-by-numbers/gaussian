//! Edge-mutant and real-Oracle-definition coverage for CR 100.2, 103.1, 903.1,
//! 903.5, 903.5a, 903.5b and 903.5c (issue #3481, PR 14).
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

const SIZE: &str = "scenarios/100/a-real-constructed-deck-needs-sixty-cards-and-four-copies.scn";
const DECK: &str = "scenarios/903/a-real-commander-deck-is-held-to-its-size-copies-and-identity.scn";
const LEAD: &str = "scenarios/903/a-real-creature-that-is-not-legendary-cannot-lead-a-commander-deck.scn";

const EDGES: &[Edge] = &[
    Edge { scenario: SIZE, mutant: "ConstructedMinimumFiftyNine", dies_on: "deck p1 size" },
    Edge { scenario: SIZE, mutant: "ConstructedFiveCopies", dies_on: "deck p2 copies" },
    Edge { scenario: DECK, mutant: "CommanderDeckNinetyNine", dies_on: "deck p1 legal" },
    Edge { scenario: DECK, mutant: "CommanderTwoCopies", dies_on: "deck p3 copies" },
    Edge { scenario: DECK, mutant: "PlainCreaturesHaveNoDeckIdentity", dies_on: "deck p4 identity" },
    Edge { scenario: LEAD, mutant: "CommanderNeedsNoLegendary", dies_on: "deck p2 commander" },
];

/// The 1-based line of the first line of `text` that is exactly `want`.
fn line_of(text: &str, want: &str) -> u32 {
    let at = text
        .lines()
        .position(|l| l.trim() == want)
        .unwrap_or_else(|| panic!("no line {want:?}"));
    at as u32 + 1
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
        assert!(!run::switch_off(e.mutant), "{} must not be a switch-off", e.mutant);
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
        assert_eq!(
            fail_line(&bad.outcome),
            line_of(&text, e.dies_on),
            "{} must die on `{}` of {}",
            e.mutant,
            e.dies_on,
            e.scenario
        );
    }
}
