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

fn run(body: &str) -> (Verdict, String) {
    let r = known::run_lines(body, 1);
    (r[0].verdict, r[0].note.clone())
}

#[test]
fn a_setup_planeswalker_gets_its_loyalty_from_the_loyalty_word() {
    // CR 306.5b applies on entering only; a setup permanent did not enter, so the case says it.
    let case = |seat: &str, is: u32| {
        run(&format!(
            r#"{{"id":"l","defs":{{"Stand-in Seer":"planeswalker loyalty 4"}},"setup":{{"p0":{{"battlefield":["Stand-in Seer"]{seat}}}}},"steps":[{{"op":"pass","seat":0}}],"expect":[{{"counter":"Stand-in Seer","kind":"loyalty","is":{is}}}]}}"#
        ))
    };
    let with = r#","loyalty":{"Stand-in Seer":4}"#;
    assert_eq!(case(with, 4), (Verdict::Passed, String::new()));
    assert_eq!(case(with, 3).0, Verdict::Different);
    assert_eq!(case("", 4).0, Verdict::Different);
    let both = r#","loyalty":{"Stand-in Seer":4},"counters":{"Stand-in Seer":{"loyalty":2}}"#;
    assert_eq!(case(both, 4).0, Verdict::NotExpressible);
    let off = r#","loyalty":{"Stand-in Gone":4}"#;
    assert_eq!(case(off, 4).0, Verdict::NotExpressible);
}

#[test]
fn a_case_may_start_before_the_first_upkeep() {
    // CR 503.1a, 603.2: a trigger of the beginning of upkeep fires only if the game passes through it.
    let case = |start: &str, steps: &str| {
        run(&format!(
            r#"{{"id":"s",{start}"defs":{{"Stand-in Chime":"enchantment triggered upkeep \"GAIN_LIFE ctx.controller, #2; RET\""}},"setup":{{"p0":{{"battlefield":["Stand-in Chime"]}}}},"steps":[{steps}],"expect":[{{"life":0,"is":22}}]}}"#
        ))
    };
    let up = r#"{"op":"pass-to","seat":0,"active":0,"step":"upkeep"},{"op":"resolve","all":true}"#;
    assert_eq!(case(r#""start":"untap","#, up), (Verdict::Passed, String::new()));
    assert_eq!(case(r#""start":"draw","#, r#"{"op":"pass","seat":0}"#).0, Verdict::Different);
    assert_eq!(case("", r#"{"op":"pass","seat":0}"#).0, Verdict::Different);
    assert_eq!(case(r#""start":"lunch","#, up).0, Verdict::NotExpressible);
}

#[test]
fn a_combat_damage_assignment_is_answered_by_its_amount() {
    // CR 510.1c, 702.19b: a trampler may put all its damage on its blocker.
    let case = |assign: &str| {
        run(&format!(
            r#"{{"id":"a","defs":{{"Stand-in Stomper":"creature 6/6 keywords trample","Stand-in Cub":"creature 2/2"}},"setup":{{"p0":{{"battlefield":["Stand-in Stomper"]}},"p1":{{"battlefield":["Stand-in Cub"]}}}},"steps":[{{"op":"pass-to","seat":0,"active":0,"step":"begin-combat"}},{{"op":"pass","seat":0}},{{"op":"pass","seat":1}},{{"op":"attack","seat":0,"card":"Stand-in Stomper","at":1}},{{"op":"pass","seat":0}},{{"op":"pass","seat":1}},{{"op":"block","seat":1,"card":"Stand-in Cub","blocks":"Stand-in Stomper"}},{{"op":"pass","seat":0}},{{"op":"pass","seat":1}},{assign}{{"op":"pass-to","seat":0,"active":0,"step":"main2"}}],"expect":[{{"life":1,"is":20}},{{"zone":"Stand-in Cub","is":"graveyard"}}]}}"#
        ))
    };
    let all = r#"{"op":"assign","seat":0,"amounts":[6]},"#;
    assert_eq!(case(all), (Verdict::Passed, String::new()));
    let some = r#"{"op":"assign","seat":0,"amounts":[2]},"#;
    assert_eq!(case(some).0, Verdict::Different);
    assert_eq!(case("").0, Verdict::NotExpressible);
    assert_eq!(case(r#"{"op":"assign","seat":0,"amounts":["x"]},"#).0, Verdict::NotExpressible);
}

#[test]
fn a_trigger_order_decision_is_answered_by_its_row() {
    // CR 603.3b: two triggers of one controller at the same upkeep are put on the stack in an order that player chooses.
    let case = |order: &str| {
        run(&format!(
            r#"{{"id":"o","start":"untap","defs":{{"Stand-in Chime":"enchantment triggered upkeep \"GAIN_LIFE ctx.controller, #3; RET\"","Stand-in Gong":"enchantment triggered upkeep \"GAIN_LIFE ctx.controller, #7; RET\""}},"setup":{{"p0":{{"battlefield":["Stand-in Chime","Stand-in Gong"]}}}},"steps":[{order}{{"op":"resolve","all":true}}],"expect":[{{"life":0,"is":30}}]}}"#
        ))
    };
    assert_eq!(case(r#"{"op":"order","seat":0,"row":0},"#), (Verdict::Passed, String::new()));
    let (v, note) = case("");
    assert_eq!(v, Verdict::NotExpressible, "{note}");
    let (v, note) = case(r#"{"op":"order","seat":0,"row":"x"},"#);
    assert_eq!(v, Verdict::NotExpressible, "{note}");
}

#[test]
fn an_activation_takes_an_x_as_a_cast_does() {
    // CR 107.3, 602.2b: the X of an activated ability is announced as it is activated.
    let case = |x: &str| {
        run(&format!(
            r#"{{"id":"x","defs":{{"Stand-in Keeper":"creature 1/1 activated {{X}}{{R}} \"GAIN_LIFE ctx.controller, ctx.x; RET\""}},"setup":{{"p0":{{"battlefield":["Stand-in Keeper"],"mana":"RRR"}}}},"steps":[{{"op":"activate","seat":0,"card":"Stand-in Keeper","ability":0{x}}},{{"op":"resolve","all":true}}],"expect":[{{"life":0,"is":22}}]}}"#
        ))
    };
    assert_eq!(case(r#","x":2"#), (Verdict::Passed, String::new()));
    assert_eq!(case(r#","x":1"#).0, Verdict::Different);
    assert_eq!(case(r#","x":"two""#).0, Verdict::NotExpressible);
}
