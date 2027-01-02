//! A host with more attached objects than its last-known record can name (CR 608.2h, 113.7a;
//! `lki_spill_kind::ATTACHED`): the list is cut short, and a count of what was attached is the number
//! that the held copy of the host keeps, however many there were. The same host with a plain trigger is
//! `scenarios/608/a-host-with-seven-attached-leaves-and-its-plain-trigger-resolves.scn`.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};

/// The counting-trigger scenario with `n` Equipment attached to its source.
fn counting(n: usize) -> String {
    let mut s = String::from(
        "scenario t\ncites 608.2h\nsource cr-rule 608.2h\nseats 2\nformat duel\n\
         def \"Card A\" oracle 499d5801-0c56-40f2-9a46-77025ed6cb87\n\
         def \"Card B\" oracle 452e3f5f-ce17-4682-966b-5cc100210aee\n\
         [setup]\ncard p1 battlefield \"Card A\" as @src\n",
    );
    for i in 0..n {
        s.push_str(&format!(
            "card p1 battlefield \"Card B\" as @e{i} attached @src\n"
        ));
    }
    s.push_str(
        "card p1 library \"Filler Card\" x 9\ncard p2 library \"Filler Card\" x 9\n\
         turn p2 end number 2\npriority p2\n\
         [actions]\np1 pass-to p1 upkeep\np1 op MOVE @src graveyard\np1 pass\np2 pass\n\
         [expect]\nzone @src graveyard\n",
    );
    // One token for each Equipment; the host is gone.
    s.push_str(&format!("count p1 battlefield {}\n", 2 * n));
    s
}

fn run_text(text: &str) -> Outcome {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &Pin::parse("608.2h\n"), &mut CoreEngine::new())
}

/// Six attached fit the list, seven and eight do not: each is counted in full.
#[test]
fn what_was_attached_is_counted_in_full_past_the_length_of_the_list() {
    for n in [6, 7, 8] {
        assert_eq!(run_text(&counting(n)), Outcome::Pass, "{n} attached");
    }
}
