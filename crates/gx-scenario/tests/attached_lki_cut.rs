//! A host with more attached objects than its last-known record holds (CR
//! 608.2h, 113.7a; `lki_spill_kind::ATTACHED`): the record is cut short and
//! only an ability that reads what was attached to its source stalls, by
//! name, never with a wrong count. The same host with a plain trigger plays on
//! (`scenarios/608/a-host-with-seven-attached-leaves-and-its-plain-trigger-resolves.scn`).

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
    s.push_str(&format!("count p1 battlefield {}\n", n + 1));
    s
}

fn run_text(text: &str) -> Outcome {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &Pin::parse("608.2h\n"), &mut CoreEngine::new())
}

/// Six attached fit the record: the count is read.
#[test]
fn six_attached_are_counted() {
    // One token per Equipment: 1 source (gone) + 6 Equipment + 6 tokens.
    let text = counting(6).replace("count p1 battlefield 7", "count p1 battlefield 12");
    assert_eq!(run_text(&text), Outcome::Pass);
}

/// Seven do not: the counting trigger stalls on the pool, never counts six.
#[test]
fn seven_attached_stall_the_counting_trigger_by_name() {
    let Outcome::Fail(p) = run_text(&counting(7)) else {
        panic!("a cut record must not pass");
    };
    let text = format!("{p:?}").to_lowercase();
    assert!(text.contains("pool"), "named capacity expected: {text}");
}
