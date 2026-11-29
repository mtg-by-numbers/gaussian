//! `CoreEngine` after the review of main (REVIEW-main F25) and the combat
//! verbs (docs/hld/16-scenarios.md, grammar; 10-combat).

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};

fn start(tape: &str) -> Outcome {
    let text = format!(
        "scenario t\ncites 103.3\nsource cr-rule 103.3\nseats 2\nstart game\n[setup]\n\
         card p1 library \"Moss Plot\" x 8\ncard p2 library \"Tide Shoal\" x 8\n{tape}\n\
         [actions]\np1 keep\np2 keep\n[expect]\ncount p1 hand 7\n"
    );
    let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &Pin::parse("103.3\n"), &mut CoreEngine::new())
}

/// F25: the deal shuffles each library in seat order (CR 103.3), and a
/// tape result names the seat whose library it orders: results for the
/// seats in the wrong order diverge.
#[test]
fn the_deal_reads_each_seats_own_shuffle() {
    let good = "tape seating p1\ntape shuffle p1 1 2 3 4 5 6 7 8\ntape shuffle p2 1 2 3 4 5 6 7 8";
    assert_eq!(start(good), Outcome::Pass);
    let swapped =
        "tape seating p1\ntape shuffle p2 1 2 3 4 5 6 7 8\ntape shuffle p1 1 2 3 4 5 6 7 8";
    assert!(
        matches!(start(swapped), Outcome::Fail(_)),
        "{:?}",
        start(swapped)
    );
}

/// The combat verbs' shapes: `attack @h SEAT|@h`, `attack done`,
/// `block @h @h`, `block done`; anything else is invalid at its line.
#[test]
fn combat_verb_shapes() {
    let head = "scenario t\ncites 508.1a\nsource cr-rule 508.1a\nseats 2\n[setup]\nturn p1 main1\n[actions]\n";
    for ok in [
        "p1 attack @a p2",
        "p1 attack @a @w",
        "p1 attack done",
        "p2 block @b @a",
        "p2 block done",
    ] {
        let text = format!("{head}{ok}\n[expect]\nlife p1 20\n");
        let parsed = dsl::parse(&text);
        assert!(parsed.is_ok(), "{ok}: {parsed:?}");
    }
    for bad in [
        "p1 attack @a",
        "p1 attack none",
        "p2 block @b",
        "p2 block @b p1",
    ] {
        let text = format!("{head}{bad}\n[expect]\nlife p1 20\n");
        let e = dsl::parse(&text).expect_err(bad);
        assert_eq!(e.line, 8, "{bad}: {e:?}");
    }
}
