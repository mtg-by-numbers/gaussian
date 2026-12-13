//! A permanent that may enter as a copy, copying others that copied nothing, is asked again by each
//! copied ability (CR 707.5, 614.5). Whoever answers, the asking ends: a choice back to a state the
//! entry already had is not offered (CR 733.2). Needs the pinned release (`.cards/oracle-grammar`).

gx_alloc::install!();

use gx_scenario::dsl::{self, Action, Arg, Step, Verb};
use gx_scenario::run::{CoreEngine, Engine};

const ECHO: &str = "87bc0b1f-49ef-4c06-9049-2c148b467882";
const MIRROR: &str = "79a71fe5-38ce-4bb5-aea0-c9b9a856d397";

/// Casts a third copier beside the two and answers every question with `pick`; how many it took.
fn asks(pick: fn(&[u32]) -> u32) -> usize {
    let src = format!(
        "scenario t\ncites 707.5\nsource cr-rule 707.5\nseats 4\nformat commander\n\
         def \"Stand-in Echo\" oracle {ECHO}\ndef \"Stand-in Mirror\" oracle {MIRROR}\n[setup]\n\
         card p2 battlefield \"Stand-in Echo\"\ncard p3 battlefield \"Stand-in Mirror\"\n\
         card p1 hand \"Stand-in Echo\" as @new\nmana p1 {{U}}{{2}}\n\
         turn p1 main1\npriority p1\n[actions]\np1 cast @new\np1 pass\np2 pass\np3 pass\np4 pass\n"
    );
    let sc = dsl::parse(&src).expect("parses");
    let mut eng = CoreEngine::new();
    eng.setup(&sc).expect("sets up");
    let mut passed = None;
    for step in &sc.steps {
        let Step::Act(a) = &step.item else { continue };
        eng.apply(a).expect("applies");
        passed = passed.or(Some(a.seat));
    }
    let seat = passed.expect("an action");
    let mut n = 0;
    while let Some(p) = eng.pending_choice().map(|p| p.expect("reads")) {
        n += 1;
        assert!(n <= 8, "the asking does not end");
        let args = vec![Arg::Int(i64::from(pick(&p.choices)))];
        eng.apply(&Action { seat, verb: Verb::Choose, args }).expect("answers");
    }
    n
}

#[test]
fn a_bot_that_always_takes_one_end_of_the_list_is_done_after_two_copiers() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("entry_copy_chain: no .cards/oracle-grammar; skipped");
        return;
    }
    // Answer 0 is "copy nothing"; the others are the permanents in battlefield order.
    assert_eq!(asks(|c| c.iter().copied().filter(|&c| c != 0).min().unwrap_or(0)), 2);
    assert_eq!(asks(|c| c.iter().copied().max().unwrap_or(0)), 2);
}
