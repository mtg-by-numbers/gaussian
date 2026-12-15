//! Edge-mutant and real-Oracle-definition coverage for CR 304.5, 402.2 and
//! 508.3e (issue #3481, PR 6).
//!
//! Each id has a scenario backed by real Oracle definitions
//! (`def "..." oracle <id>`; 508.3e has no printed card in the card data, so its
//! scenario uses scenario definitions) that passes on the real engine, and a scoped edge
//! mutant whose name is not a whole-rule switch-off (`!run::switch_off`) that
//! kills it on an `[expect]` fact, at the named line, past the checks the rule
//! passes with its edge broken.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{dsl, ledger, run};

/// One edge mutant: its scenario, the mutant, and the `[expect]` line it must
/// die on (the line's text), with whole-rule mutants that must die earlier.
struct Edge {
    scenario: &'static str,
    mutant: &'static str,
    dies_on: &'static str,
    whole: &'static [&'static str],
    /// Whether a printed card carries the rule's words (one does not for 508.3e).
    real: bool,
}

const EDGES: &[Edge] = &[
    Edge {
        scenario: "scenarios/402/a-real-hand-may-grow-past-seven-until-cleanup.scn",
        mutant: "HandCappedAtSevenOnDraw",
        dies_on: "count p2 hand 8",
        whole: &[],
        real: true,
    },
    Edge {
        scenario: "scenarios/304/a-real-flash-creature-is-cast-with-a-spell-on-the-stack.scn",
        mutant: "FlashListedOnlyOnEmptyStack",
        dies_on: "castable @cat",
        whole: &[],
        real: true,
    },
    Edge {
        scenario: "scenarios/508/an-attack-trigger-fires-once-for-each-player-attacked.scn",
        mutant: "AttackersMergedIntoFirstOpponent",
        dies_on: "events TriggerPend 2",
        whole: &[],
        real: false,
    },
];

/// The 1-based line of the `n`th line of `text` that is exactly `want`.
fn line_of(text: &str, want: &str, n: usize) -> u32 {
    let at = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.trim() == want)
        .nth(n)
        .unwrap_or_else(|| panic!("no line {want:?} (#{n})"));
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
        assert_eq!(
            sc.defs.iter().any(|d| d.item.oracle.is_some()),
            e.real,
            "{} has the wrong kind of definition",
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
            line_of(&text, e.dies_on, 0),
            "{} must die on `{}` of {}",
            e.mutant,
            e.dies_on,
            e.scenario
        );
        for w in e.whole {
            let wm = Mutation::by_name(w).unwrap_or_else(|| panic!("{w} registered"));
            let (wb, ww) =
                run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(wm));
            assert_eq!(ww, Some(run::Failure::Expectation), "{w}: {:?}", wb.outcome);
            let whole = fail_line(&wb.outcome);
            assert!(
                whole <= edge,
                "{w} (line {whole}) must die no later than the edge mutant {} (line {edge})",
                e.mutant
            );
        }
    }
}
