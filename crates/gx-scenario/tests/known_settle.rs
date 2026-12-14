//! The known-results runner: a `resolve` for a seat, a card that left the
//! battlefield read for counters, and the half of a Room a cast names
//! (docs/compliance.md, "Known results").

gx_alloc::install!();

use gx_scenario::known::{self, Verdict};

const DEFS: &str = r#""defs":{"Stand-in Mourner":"creature 1/1 triggered dies this \"GAIN_LIFE ctx.controller, #3; RET\"","Stand-in Jab":"instant cost {R} target player does \"LOSE_LIFE r0, #3; RET\""}"#;

fn four(body: &str) -> (Verdict, String) {
    let r = known::run_lines(&format!(r#"{{"id":"w","seats":4,{DEFS},{body}}}"#), 1);
    (r[0].verdict, r[0].note.clone())
}

/// Four seats: p2 and p3 each hold a creature that gains its controller 3 life as it dies.
fn two_dying(resolve: &str, expect: &str) -> (Verdict, String) {
    let body = format!(
        r#""setup":{{"p2":{{"battlefield":["Stand-in Mourner"]}},"p3":{{"battlefield":["Stand-in Mourner"]}}}},"steps":[{{"op":"move","seat":2,"card":"Stand-in Mourner","to":"graveyard"}},{{"op":"move","seat":3,"card":"Stand-in Mourner#2","to":"graveyard"}},{resolve}],"expect":[{expect}]"#
    );
    four(&body)
}

/// p0 casts a jab at p1; the card is in the graveyard after it.
fn verdict(expect: &str) -> (Verdict, String) {
    four(&format!(
        r#""setup":{{"p0":{{"hand":["Stand-in Jab"],"mana":"R"}}}},"steps":[{{"op":"cast","seat":0,"card":"Stand-in Jab","targets":["p1"]}},{{"op":"resolve"}}],"expect":[{expect}]"#
    ))
}

#[test]
fn a_resolve_of_all_for_a_seat_runs_until_that_seat_holds_priority() {
    let both = r#"{"life":2,"is":23},{"life":3,"is":23}"#;
    // After the triggers, p2 (not the active seat) holds priority, so its own pass is the next action.
    let ok = r#"{"op":"resolve","all":true,"seat":2},{"op":"pass","seat":2}"#;
    assert_eq!(two_dying(ok, both), (Verdict::Passed, String::new()));
    // Without the seat the run ends at p1's priority, and p2's pass is not its turn to act.
    let (v, note) = two_dying(r#"{"op":"resolve","all":true},{"op":"pass","seat":2}"#, both);
    assert_eq!(v, Verdict::Different, "{note}");
    let (v, note) = two_dying(r#"{"op":"resolve","all":true,"seat":"x"}"#, both);
    assert_eq!(v, Verdict::NotExpressible, "{note}");
    let (v, note) = two_dying(r#"{"op":"resolve","seat":2}"#, both);
    assert_eq!((v, note.as_str()), (Verdict::NotExpressible, "`seat` is read on a `resolve` step of `all` only"));
}

#[test]
fn a_card_that_left_the_battlefield_has_no_counters() {
    // CR 122.2, 400.7: a card in the graveyard is a new object with none.
    let held = r#"{"counter":"Stand-in Jab","kind":"+1/+1","is":0}"#;
    assert_eq!(verdict(held), (Verdict::Passed, String::new()));
    let (v, note) = verdict(r#"{"counter":"Stand-in Jab","kind":"+1/+1","is":1}"#);
    assert_eq!(v, Verdict::Different, "{note}");
}

/// Four seats; p0 holds a stand-in Room whose left half costs {R} and whose right half costs {U}{U}.
fn room(cast: &str, mana: &str) -> (Verdict, String) {
    let defs = r#""defs":{"Stand-in Hall":"enchantment cost {R}{U}{U} half \"Stand-in Left\" half \"Stand-in Right\" layout room","Stand-in Left":"enchantment cost {R}","Stand-in Right":"enchantment cost {U}{U}"}"#;
    let body = format!(
        r#"{{"id":"r","seats":4,{defs},"setup":{{"p0":{{"hand":["Stand-in Hall"],"mana":"{mana}"}}}},"steps":[{{"op":"cast","seat":0,"card":"Stand-in Hall"{cast}}},{{"op":"resolve","all":true}}],"expect":[{{"zone":"Stand-in Hall","is":"battlefield"}}]}}"#
    );
    let r = known::run_lines(&body, 1).remove(0);
    (r.verdict, r.note)
}

#[test]
fn a_room_is_cast_as_the_half_the_case_names() {
    // CR 709.5: a Room is cast as either half, paying that half's cost.
    assert_eq!(room(r#","as":"half","face":1"#, "R"), (Verdict::Passed, String::new()));
    assert_eq!(room(r#","as":"half","face":2"#, "UU"), (Verdict::Passed, String::new()));
    // The second half costs {U}{U}: one red mana does not pay it.
    let (v, note) = room(r#","as":"half","face":2"#, "R");
    assert_eq!(v, Verdict::Different, "{note}");
    let (v, note) = room(r#","as":"half","face":"left""#, "R");
    assert_eq!((v, note.as_str()), (Verdict::NotExpressible, "`face` is not a number from 1"));
}
