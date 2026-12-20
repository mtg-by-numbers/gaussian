//! An activated ability whose most uses each turn is a count of permanents
//! (CR 602.5, 602.5b) is counted past the eight marks a fixed most keeps
//! (#6436): its uses are one tally for the ability (`gx-core`
//! `activate::costs::loyalty::tally`). Invented cards, no card data.
//! `CoreEngine` refuses an action that allocates, so each pass also proves
//! zero allocations inside the engine.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{self, CoreEngine, Outcome};

fn pin() -> Pin {
    Pin::parse("602.5b\n")
}

/// A scenario of two seats in a duel, p1 in its first main phase with
/// priority: the `def` lines, the `[setup]` cards and then `body`.
fn text(defs: &str, cards: &str, body: &str) -> String {
    format!(
        "scenario t\ncites 602.5b\nsource cr-rule 602.5b\nseats 2\nformat duel\n{defs}\n[setup]\n\
         {cards}\ncard p1 library \"Filler\" x 3\ncard p2 library \"Filler\" x 3\n\
         turn p1 main1\npriority p1\n{body}"
    )
}

/// One use of ability `ab` of `@src`, resolved.
fn use_once(ab: u8) -> String {
    format!("[actions]\np1 activate @src ability {ab}\np1 pass\np2 pass\n")
}

const ENGINE: &str = "def \"Tally Engine\" artifact activated {0} \"GAIN_LIFE ctx.controller, #1; RET\" \
                      max-per-turn-count \"you-control land\"\ndef \"Moor Flat\" land";

/// Ten lands, ten uses: each of uses nine and ten is offered and resolves,
/// and an eleventh is not; the wrong engine that keeps eight uses refuses the
/// ninth.
#[test]
fn ten_lands_give_ten_uses_in_a_turn() {
    let mut body = String::new();
    for k in 1..=10 {
        body += &use_once(0);
        let offered = if k < 10 { "offered" } else { "not-offered" };
        body += &format!("[expect]\nlife p1 {}\n{offered} activate @src 0\n", 20 + k);
    }
    let cards = "card p1 battlefield \"Tally Engine\" as @src\ncard p1 battlefield \"Moor Flat\" x 10";
    let sc = dsl::parse(&text(ENGINE, cards, &body)).unwrap_or_else(|p| panic!("parse: {p:?}"));
    assert_eq!(run::run(&sc, &pin(), &mut CoreEngine::new()), Outcome::Pass);
    let capped = run::run(&sc, &pin(), &mut CoreEngine::mutant(Mutation::ActCountUsesCapped));
    assert!(matches!(capped, Outcome::Fail(_)), "{capped:?}");
}

/// Two count-limited abilities of one permanent keep their own tallies, and
/// a new turn starts both again (CR 602.5b).
#[test]
fn two_counted_abilities_of_one_permanent_count_apart() {
    let defs = "def \"Twin Tally\" artifact \
                activated {0} \"GAIN_LIFE ctx.controller, #1; RET\" max-per-turn-count \"you-control land\" \
                activated {0} \"GAIN_LIFE ctx.controller, #2; RET\" max-per-turn-count \"you-control land\"\n\
                def \"Moor Flat\" land";
    let cards = "card p1 battlefield \"Twin Tally\" as @src\ncard p1 battlefield \"Moor Flat\" x 2";
    let body = [
        use_once(0),
        use_once(0),
        "[expect]\nlife p1 22\nnot-offered activate @src 0\noffered activate @src 1\n".into(),
        use_once(1),
        "[expect]\nlife p1 24\noffered activate @src 1\n".into(),
        use_once(1),
        "[expect]\nlife p1 26\nnot-offered activate @src 0\nnot-offered activate @src 1\n".into(),
        "[actions]\np1 pass-to p2 main1\np2 pass-to p1 main1\n".into(),
        "[expect]\noffered activate @src 0\noffered activate @src 1\n".into(),
    ]
    .concat();
    let sc = dsl::parse(&text(defs, cards, &body)).unwrap_or_else(|p| panic!("parse: {p:?}"));
    assert_eq!(run::run(&sc, &pin(), &mut CoreEngine::new()), Outcome::Pass);
}
