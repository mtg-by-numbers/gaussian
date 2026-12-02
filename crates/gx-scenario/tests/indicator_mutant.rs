//! `IndicatorIgnored` drops only the colour-indicator bits while preserving
//! colours granted by the mana cost (CR 204.2, 202.2e).

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};

fn run_case(def_line: &str, name: &str, expect: &str, mutation: Mutation) -> Outcome {
    let text = format!(
        "scenario t\ncites 204.2 202.2e\nsource cr-rule 204.2\nseats 2\n{def_line}\n\
         [setup]\ncard p1 battlefield \"{name}\" as @p\n\
         card p1 library \"Filler\" x 3\ncard p2 library \"Filler\" x 3\n\
         turn p1 main1\npriority p1\n[expect]\n{expect}\n"
    );
    let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    let pin = Pin::parse("204.2\n202.2e\n");
    run::run(&sc, &pin, &mut CoreEngine::mutant(mutation))
}

/// A def with both a coloured mana cost and an overlapping colour indicator
/// (`cost {G} colour G U`) keeps the mana cost's colour `G` when
/// `IndicatorIgnored` drops the indicator, rather than becoming colourless.
#[test]
fn indicator_ignored_preserves_overlapping_mana_cost_colour() {
    let def = "def \"Green Prism\" creature 2/2 cost {G} colour G U";
    assert_eq!(
        run_case(def, "Green Prism", "colour @p G U", Mutation::None),
        Outcome::Pass
    );
    assert_eq!(
        run_case(
            def,
            "Green Prism",
            "colour @p G",
            Mutation::IndicatorIgnored
        ),
        Outcome::Pass
    );
    assert!(matches!(
        run_case(
            def,
            "Green Prism",
            "colour @p G U",
            Mutation::IndicatorIgnored
        ),
        Outcome::Fail(_)
    ));
}

/// Indicator-only defs (no mana cost or `{0}` mana cost) still become
/// colourless under `IndicatorIgnored`, so CR 204.2 / 202.2e scenarios kill it.
#[test]
fn indicator_ignored_makes_indicator_only_defs_colourless() {
    for (def, name) in [
        (
            "def \"No Cost Prism\" creature 2/2 colour U",
            "No Cost Prism",
        ),
        (
            "def \"Zero Cost Prism\" creature 2/2 cost {0} colour U",
            "Zero Cost Prism",
        ),
    ] {
        assert_eq!(
            run_case(def, name, "colour @p U", Mutation::None),
            Outcome::Pass
        );
        assert_eq!(
            run_case(def, name, "colourless @p", Mutation::IndicatorIgnored),
            Outcome::Pass
        );
        assert!(matches!(
            run_case(def, name, "colour @p U", Mutation::IndicatorIgnored),
            Outcome::Fail(_)
        ));
    }
}

/// Devoid keeps the face colourless regardless of `IndicatorIgnored`
/// (CR 702.114a, 604.3).
#[test]
fn indicator_ignored_keeps_devoid_colourless() {
    let def = "def \"Devoid Prism\" creature 2/2 cost {G} colour U keywords devoid";
    assert_eq!(
        run_case(def, "Devoid Prism", "colourless @p", Mutation::None),
        Outcome::Pass
    );
    assert_eq!(
        run_case(
            def,
            "Devoid Prism",
            "colourless @p",
            Mutation::IndicatorIgnored
        ),
        Outcome::Pass
    );
}
