//! Edge-mutant and real-Oracle-definition coverage for CR 702.9b, 702.13b,
//! 702.17b, 702.31b and 702.36b (issue #3481, PR 7).
//!
//! Each id has a scenario backed by real Oracle definitions
//! (`def "..." oracle <id>`) that passes on the real engine, and a scoped edge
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
}

const EDGES: &[Edge] = &[
    Edge {
        scenario: "scenarios/702/a-real-flier-may-block-a-creature-without-flying.scn",
        mutant: "FlierBlocksOnlyFliers",
        dies_on: "offered block @guard @runner",
        whole: &[],
    },
    Edge {
        scenario: "scenarios/702/a-real-reach-creature-blocks-a-flier.scn",
        mutant: "ReachNeedsFlyingToBlockFlier",
        // An engine point: with its one legal block gone, the defender is
        // asked no blockers decision at all.
        dies_on: "decision p2 blockers blockers",
        whole: &[],
    },
    Edge {
        scenario: "scenarios/702/a-real-intimidate-creature-is-blocked-by-an-artifact-creature.scn",
        mutant: "IntimidateBlockedByColourOnly",
        // As above: the golem's block was the only legal one.
        dies_on: "decision p2 blockers blockers",
        whole: &[],
    },
    Edge {
        scenario: "scenarios/702/a-real-fear-creature-is-blocked-by-a-black-creature.scn",
        // An engine point: with the black blocker's one legal block gone,
        // the defender is asked no blockers decision at all.
        mutant: "FearArtifactOnly",
        dies_on: "decision p2 blockers blockers",
        whole: &[],
    },
    Edge {
        scenario: "scenarios/702/a-real-horsemanship-creature-may-block-a-creature-without-it.scn",
        mutant: "HorsemanshipBlocksOnlyRiders",
        dies_on: "offered block @guard @runner",
        whole: &[],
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
