//! The enter family (`gx_front::lower::enter`): a permanent's own entry
//! modifiers (CR 614.1c, 614.1d, 614.12, 122.6) lower to `Ability::Enter`, in each
//! shape the family takes (tapped, with constant counters, with X counters,
//! both), and the four shapes it leaves for later refuse by name: a
//! condition, a payment, a choice, a counter amount that is neither a
//! constant nor X. A replacement from elsewhere keeps today's refusal. The
//! samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Counter;
use gx_front::ir::enter::Entry;
use gx_front::ir::flow::Cond;
use gx_front::ir::value::Cmp;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, enter};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const SELF_ENTERS: &str = r#"{"Enter":{"objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;

fn modify(change: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ModifyEvent","args":{{"change":{change}}}}},"result":4294967295}}}}"#
    )
}

const TAPPED: &str = r#"{"SetTapped":true}"#;

fn counters(kind: &str, amount: &str) -> String {
    format!(r#"{{"AddCounters":{{"kind":{kind},"amount":{amount}}}}}"#)
}

const PLUS: &str = r#"{"PowerToughness":[1,1]}"#;
const MINUS: &str = r#"{"PowerToughness":[-1,-1]}"#;

/// A replacement ability with `active`, `event` and the instructions `body`.
fn replacement(active: &str, event: &str, body: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"{active}","event":{event},"body":{{"instructions":[{}]}}}}}}"#,
        body.join(",")
    ))
}

fn own(body: &[String]) -> Result<Ability, String> {
    ability::ability(&replacement("SourceEntering", SELF_ENTERS, body))
}

fn entry(body: &[String]) -> Entry {
    match own(body) {
        Ok(Ability::Enter(e)) => *e,
        other => panic!("not an entry: {other:?}"),
    }
}

fn refusal(r: Result<Ability, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn enter_registers_its_kinds() {
    for k in [
        "Ability::Replacement",
        "ReplacementActive::SourceEntering",
        "ReplacementEvent::Enter",
        "Operation::ModifyEvent",
        "EventChange::SetTapped",
        "EventChange::AddCounters",
    ] {
        assert!(enter::KINDS.contains(&k), "{k}");
    }
}

/// CR 614.1d: "enters tapped".
#[test]
fn enters_tapped_lowers() {
    let e = entry(&[modify(TAPPED)]);
    assert_eq!(
        e,
        Entry {
            tapped: true,
            tapped_if: None,
            counters: vec![],
            grants: vec![],
            choose: None,
            reveal: None,
            copy: None,
            neither_becomes: None,
            gives: None,
            either: None,
        }
    );
}

/// CR 122.6: "enters with two +1/+1 counters"; X counters (107.3m); both
/// changes in one body; a -1/-1 kind.
#[test]
fn enters_with_counters_lowers() {
    let two = r#"{"kind":"Constant","args":2}"#;
    let x = r#"{"kind":"CastX","args":{"kind":"Source"}}"#;
    assert_eq!(
        entry(&[modify(&counters(PLUS, two))]).counters,
        vec![(Counter::PlusOne, Num::Fixed(2))]
    );
    assert_eq!(
        entry(&[modify(&counters(PLUS, x))]).counters,
        vec![(Counter::PlusOne, Num::X)]
    );
    let both = entry(&[modify(TAPPED), modify(&counters(MINUS, two))]);
    assert!(both.tapped);
    assert_eq!(both.counters, vec![(Counter::MinusOne, Num::Fixed(2))]);
}

/// The four shapes left for later briefs refuse by name.
#[test]
fn the_four_named_shapes_refuse() {
    let cond = r#"{"kind":"If","args":{}}"#.to_owned();
    assert_eq!(refusal(own(&[cond])), "shape:enter condition");
    let pay = r#"{"kind":"Effect","args":{"operation":{"kind":"PayCost","args":{}}}}"#;
    assert_eq!(refusal(own(&[pay.to_owned()])), "shape:enter payment");
    for choose in ["ChooseValue", "ChooseObjects"] {
        let c = format!(
            r#"{{"kind":"Effect","args":{{"operation":{{"kind":"{choose}","args":{{}}}}}}}}"#
        );
        assert_eq!(refusal(own(&[c])), "shape:enter choice");
    }
    // A card in exile may be face down, with no characteristics: no entry counts those cards.
    let counted = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Shared":"Exile"}}}}"#;
    assert_eq!(
        refusal(own(&[modify(&counters(PLUS, counted))])),
        "shape:enter counter amount"
    );
}

/// A replacement from a permanent on the battlefield, or of another
/// object's entering, is not this family's.
#[test]
fn other_replacements_keep_their_refusals() {
    let r = replacement("Battlefield", SELF_ENTERS, &[modify(TAPPED)]);
    assert_eq!(refusal(ability::ability(&r)), "Ability::Replacement");
    let other = r#"{"Enter":{"objects":{"kind":"Any"}}}"#;
    let r = replacement("SourceEntering", other, &[modify(TAPPED)]);
    assert_eq!(refusal(ability::ability(&r)), "shape:enter event");
    let a = json(r#"{"kind":"Replacement","args":{}}"#);
    assert_eq!(refusal(ability::ability(&a)), "Ability::Replacement");
}

/// An `If` whose `then` is `then` (a list of instructions) and whose
/// `otherwise` is `other`, testing `condition`.
fn when(condition: &str, then: &[String], other: &[String]) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{condition},"then":{{"instructions":[{}]}},"otherwise":{{"instructions":[{}]}}}}}}"#,
        then.join(","),
        other.join(",")
    )
}

const CONTROLS_PLANESWALKER: &str = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Planeswalker"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;

fn not(c: &str) -> String {
    format!(r#"{{"kind":"Not","args":{c}}}"#)
}

/// CR 614.1c, 608.2c: "enters tapped unless you control a Planeswalker" is
/// one `If` over `Not` of a count; the condition is `flow::condition`'s.
#[test]
fn enters_tapped_unless_lowers_its_condition() {
    let i = when(&not(CONTROLS_PLANESWALKER), &[modify(TAPPED)], &[]);
    let e = entry(&[i]);
    assert!(!e.tapped, "it is not unconditionally tapped");
    assert!(e.counters.is_empty());
    match e.tapped_if {
        Some(Cond::Not(c)) => assert!(matches!(*c, Cond::Compare(_, Cmp::Ge, _))),
        other => panic!("{other:?}"),
    }
    let any =
        format!(r#"{{"kind":"AnyOf","args":[{CONTROLS_PLANESWALKER},{CONTROLS_PLANESWALKER}]}}"#);
    let e = entry(&[when(&not(&any), &[modify(TAPPED)], &[])]);
    assert!(matches!(e.tapped_if, Some(Cond::Not(c)) if matches!(*c, Cond::Any(_))));
}

/// Any other `If` stays refused: an `otherwise`, a `then` that is not only
/// "tapped", another instruction beside it, a condition of another kind.
#[test]
fn other_if_bodies_keep_their_refusals() {
    let c = not(CONTROLS_PLANESWALKER);
    let tapped = modify(TAPPED);
    let with_else = when(
        &c,
        std::slice::from_ref(&tapped),
        std::slice::from_ref(&tapped),
    );
    assert_eq!(refusal(own(&[with_else])), "shape:enter condition");
    let counted = modify(&counters(PLUS, r#"{"kind":"Constant","args":2}"#));
    let tapped_and_counters = when(&c, &[counted, tapped.clone()], &[]);
    assert_eq!(
        refusal(own(&[tapped_and_counters])),
        "shape:enter condition"
    );
    let beside = [when(&c, std::slice::from_ref(&tapped), &[]), tapped.clone()];
    assert_eq!(refusal(own(&beside)), "shape:enter condition");
    let paid = r#"{"kind":"PaymentChosen","args":{}}"#;
    let odd = when(paid, &[tapped], &[]);
    assert_eq!(refusal(own(&[odd])), "Condition::PaymentChosen");
}

/// CR 614.1c, 702.33d, 608.2c: "if it was kicked, it enters with two +1/+1
/// counters" is one `If` whose `then` only adds counters: each amount lowers
/// to `Value::When` of the condition, and nothing else of the entry is set.
#[test]
fn a_conditional_counter_amount_lowers_to_when() {
    let kicked = r#"{"kind":"ObjectMatches","args":{"filter":{"kind":"State","args":"Kicked"},"object":{"kind":"Source"}}}"#;
    let two = modify(&counters(PLUS, r#"{"kind":"Constant","args":2}"#));
    let e = entry(&[when(kicked, &[two], &[])]);
    assert!(!e.tapped && e.tapped_if.is_none() && e.choose.is_none());
    match e.counters.as_slice() {
        [(Counter::PlusOne, Num::When(c, n))] => {
            assert_eq!(**c, Cond::Kicked);
            assert_eq!(**n, Num::Fixed(2));
        }
        other => panic!("{other:?}"),
    }
    // Two counter kinds under one condition: each amount carries it.
    let minus = modify(&counters(MINUS, r#"{"kind":"Constant","args":1}"#));
    let plus = modify(&counters(PLUS, r#"{"kind":"Constant","args":1}"#));
    let e = entry(&[when(kicked, &[plus, minus], &[])]);
    assert_eq!(e.counters.len(), 2);
    assert!(e.counters.iter().all(|(_, n)| matches!(n, Num::When(..))));
}

/// CR 614.1c, 614.12: "raid: it enters with a +1/+1 counter if you attacked
/// this turn" is spelled as the entering object's controller's attack
/// history; in its own entry that controller is "you", so the amount is
/// `When` of the controller's attack history, as an intervening "if" reads it.
#[test]
fn a_raid_entry_reads_the_entering_controller_as_you() {
    let raid = r#"{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"Player":{"event":"Attacks","objects":null,"players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventSubject"}}}}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;
    let one = modify(&counters(PLUS, r#"{"kind":"Constant","args":1}"#));
    let e = entry(&[when(raid, &[one], &[])]);
    match e.counters.as_slice() {
        [(Counter::PlusOne, Num::When(c, n))] => {
            assert!(matches!(
                **c,
                Cond::Compare(Num::Expr(_), Cmp::Ge, Num::Fixed(1))
            ));
            assert_eq!(**n, Num::Fixed(1));
        }
        other => panic!("{other:?}"),
    }
}

/// The release's reveal land: an optional payment of one revealed card
/// matching a filter, then tapped when it was not made.
fn reveal_body(count: i64, optional: bool, random: bool) -> Vec<String> {
    let pay = format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"PayCost","args":{{"cost":{{"parts":[{{"Reveal":{{"count":{{"Exactly":{{"kind":"Constant","args":{count}}}}},"filter":{{"kind":"Subtype","args":"Island"}},"random":{random}}}}}]}},"optional":{optional},"player":{{"kind":"AbilityController"}}}}}},"result":0}}}}"#
    );
    let tapped = modify(TAPPED);
    let ifs = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Not","args":{{"kind":"PaymentChosen","args":0}}}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{tapped}]}}}}}}"#
    );
    vec![pay, ifs]
}

/// CR 614.1c, 614.12, 701.20a: "you may reveal an Island card from your hand;
/// if you don't, it enters tapped" is `reveal` of "such a card in hand".
#[test]
fn a_reveal_land_lowers_to_a_hand_test() {
    let e = entry(&reveal_body(1, true, false));
    assert!(!e.tapped && e.choose.is_none() && e.counters.is_empty());
    assert!(e.tapped_if.is_none());
    let Some(c) = e.reveal else {
        panic!("{:?}", e.reveal)
    };
    let s = format!("{c:?}");
    assert!(
        s.contains("zone: Hand") && s.contains("Subtype(\"Island\")") && s.contains("Ge"),
        "{s}"
    );
}

/// A reveal of another count, one that is not optional or is random keeps
/// the payment refusal.
#[test]
fn another_reveal_payment_refuses() {
    for (n, opt, rnd) in [(2, true, false), (1, false, false), (1, true, true)] {
        assert_eq!(
            refusal(own(&reveal_body(n, opt, rnd))),
            "shape:enter payment",
            "{n} {opt} {rnd}"
        );
    }
}

fn of_choice(amount: &str, distinct: bool) -> String {
    format!(
        r#"{{"Entry":{{"CountersOfChoice":{{"amount":{amount},"distinct":{distinct},"kinds":[{PLUS},{MINUS},{{"PowerToughness":[1,0]}}]}}}}}}"#
    )
}

/// CR 614.12a: one counter of a kind its controller chooses, or one each of two kinds of three. Two
/// counters of one chosen kind, and a number that is no constant, refuse.
#[test]
fn a_choice_of_counters_lowers_to_the_kinds_and_how_many() {
    let n = |n: u8| format!(r#"{{"kind":"Constant","args":{n}}}"#);
    for (take, distinct) in [(1, false), (2, true)] {
        let e = entry(&[modify(&of_choice(&n(take), distinct))]);
        let either = e.either.expect("a choice");
        assert_eq!((either.kinds.len(), either.take), (3, take));
        assert_eq!(either.kinds[..2], [Counter::PlusOne, Counter::MinusOne]);
        assert_eq!((either.when, e.counters.len()), (None, 0));
    }
    let x = r#"{"kind":"CastX","args":{"kind":"Source"}}"#;
    for body in [of_choice(&n(2), false), of_choice(x, true)] {
        let why = refusal(own(&[modify(&body)]));
        assert_eq!(why, "shape:enter counter choice", "{body}");
    }
}
