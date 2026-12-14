//! A count of what was attached to an ability's source that is gone names
//! each attached object by slot and incarnation (CR 608.2h, 113.7a;
//! `lki_spill_kind::ATTACHED`). An object that only changed zones since is
//! still counted; one that ceased to exist (a token), or whose slot a new
//! object took, is not in any slot any more and nothing keeps what it was, so
//! the count stalls on the last-known record by name, never with a wrong count.

gx_alloc::install!();

use gx_scenario::dsl;
use gx_scenario::ledger::Pin;
use gx_scenario::run::{self, CoreEngine, Outcome};

const HEAD: &str = "scenario t\ncites 608.2h 113.7a\nsource cr-rule 608.2h\nseats 4\n\
    format commander\n\
    def \"Card A\" oracle 499d5801-0c56-40f2-9a46-77025ed6cb87\n\
    def \"Card B\" oracle 452e3f5f-ce17-4682-966b-5cc100210aee\n\
    [setup]\ncard p1 battlefield \"Card A\" as @src\n\
    card p1 battlefield \"Card B\" as @eq1 attached @src\n\
    card p1 battlefield \"Card B\" token as @eq2 attached @src\n\
    card p1 battlefield \"Card B\" as @spare\n\
    card p1 library \"Filler Card\" x 9\ncard p2 library \"Filler Card\" x 9\n\
    card p3 library \"Filler Card\" x 9\ncard p4 library \"Filler Card\" x 9\n\
    turn p4 end number 2\npriority p4\n";

/// The scenario: the source dies with its trigger on the stack, then `mid`
/// happens, then the trigger resolves; `expect` is the check.
fn text(mid: &str, expect: &str) -> String {
    format!(
        "{HEAD}[actions]\np4 pass-to p1 upkeep\np1 op MOVE @src graveyard\n{mid}\
         p1 pass\np2 pass\np3 pass\np4 pass\n[expect]\nzone @src graveyard\n{expect}"
    )
}

fn run_text(text: &str) -> Outcome {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("parse: {p:?}"));
    run::run(&sc, &Pin::parse("608.2h\n113.7a\n"), &mut CoreEngine::new())
}

fn stalls_on_lki(text: &str) {
    let Outcome::Fail(p) = run_text(text) else {
        panic!("a stale record must not pass");
    };
    let t = format!("{p:?}").to_lowercase();
    assert!(t.contains("lki"), "named capacity expected: {t}");
}

/// The token ceases before the trigger resolves: it was attached as the
/// source left, and what it was is gone, so the count stalls.
#[test]
fn a_token_that_ceased_stalls_the_count() {
    stalls_on_lki(&text("p1 op MOVE @eq2 graveyard\n", "tokens p1 2 creature\n"));
}

/// The ceased token's slot is taken by a new Equipment token before the
/// trigger resolves: the new one is not what was attached.
#[test]
fn a_new_object_in_the_slot_is_not_counted_in_its_place() {
    let mid = "p1 op MOVE @eq2 graveyard\np1 op CREATE_TOKEN_COPY @spare p1\n";
    stalls_on_lki(&text(mid, "tokens p1 2 creature\n"));
}

/// A card that only changed zones since is still counted (a token still
/// attached is read in place): two Cat tokens, one per attached Equipment.
#[test]
fn a_card_that_changed_zones_is_counted() {
    let o = run_text(&text("p1 op MOVE @eq1 graveyard\n", "tokens p1 2 creature\n"));
    assert_eq!(o, Outcome::Pass);
}
