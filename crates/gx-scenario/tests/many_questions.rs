//! Very many tokens that each ask as they enter (CR 614.12a, 702.136a), at four seats: every one is
//! asked, or the action stops at a counted limit. None enters unasked. Needs the pinned release
//! (`.cards/oracle-grammar`).

gx_alloc::install!();

use gx_scenario::dsl::{self, Action, Arg, Step, Verb};
use gx_scenario::run::{CoreEngine, Engine, Refusal};

/// Player 1 copies each of the `n` creatures with riot of player 4 and takes the counter for each:
/// the questions answered, and what stopped the game, if anything did.
fn answered(n: usize) -> (usize, Option<Refusal>) {
    let src = format!(
        "scenario t\ncites 614.12a\nsource cr-rule 614.12a\nseats 4\nformat commander\n\
         def \"Card C\" oracle 690bd111-5b32-4156-b650-9afad3d6ef3d\n\
         def \"Card R\" oracle 1003304f-af01-4235-af82-6ef901bd00bf\n[setup]\n\
         card p4 battlefield \"Card R\" x {n}\ncard p1 hand \"Card C\" as @spell\n\
         mana p1 {{7}}{{U}}{{U}}\nturn p1 main1\npriority p1\n\
         [actions]\np1 cast @spell target p4\np1 pass\np2 pass\np3 pass\np4 pass\n"
    );
    let sc = dsl::parse(&src).expect("parses");
    let mut eng = CoreEngine::new();
    eng.setup(&sc).expect("sets up");
    let mut seat = None;
    for step in &sc.steps {
        let Step::Act(a) = &step.item else { continue };
        eng.apply(a).expect("applies");
        seat = seat.or(Some(a.seat));
    }
    let seat = seat.expect("an action");
    let mut asked = 0;
    while let Some(p) = eng.pending_choice() {
        p.expect("reads");
        let args = vec![Arg::Int(0)];
        if let Err(why) = eng.apply(&Action { seat, verb: Verb::Choose, args }) {
            return (asked, Some(why));
        }
        asked += 1;
    }
    (asked, None)
}

#[test]
fn a_token_that_asks_is_asked_or_the_game_stops() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("many_questions: no .cards/oracle-grammar; skipped");
        return;
    }
    let (asked, why) = answered(200);
    assert!(why.is_none(), "{why:?}");
    assert_eq!(asked, 200);
    // The undo record of the last answer, which creates every token, is full.
    let (asked, why) = answered(220);
    let why = format!("{:?}", why.expect("a counted stop"));
    assert!(why.contains("CapacityExceeded { what: Undo"), "{why}");
    assert_eq!(asked, 219);
}
