//! "Exiled this way" and "put into a graveyard this way" (`lower::arrived`; CR 608.2c, 614.6): the
//! release writes the objects that reached a zone as `TransitionWhere { from, to, phase, result }`.
//! One that names an earlier move to exile or an earlier mill is that instruction's moved set; every
//! other keeps its refusal. Also the one pair of returns `lower::two_returns` reads apart (#6988).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;

/// Ability JSON of a spell with these instructions, lowered and shown.
fn spell(ins: &[String]) -> Result<String, String> {
    let s = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}"#,
        ins.join(",")
    );
    let v: Value = parse(s.as_bytes()).expect("sample JSON parses");
    ability(&v).map(|a| format!("{a:?}"))
}

fn effect(op: &str, args: &str, result: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"{op}","args":{{{args}}}}}}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const CREATURES: &str = r#"{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}"#;

/// "Exile all creatures", result 0.
fn exile() -> String {
    let dest = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
    effect("Move", &format!(r#""destination":{dest},"objects":{CREATURES},"qualifiers":[]"#), 0)
}

/// "Mill three cards", result 0.
fn mill() -> String {
    effect("Mill", &format!(r#""amount":{{"kind":"Constant","args":3}},"players":{YOU}"#), 0)
}

/// "Destroy all creatures", result 0.
fn destroy() -> String {
    effect("Destroy", &format!(r#""objects":{CREATURES},"regeneration":true"#), 0)
}

/// Gain 1 life for each object that went `from` `to` in result `r`, in `phase`.
fn gain(from: &str, to: &str, phase: &str, r: u32) -> String {
    let set = format!(
        r#"{{"kind":"TransitionWhere","args":{{"from":{from},"to":"{to}","phase":"{phase}","result":{r}}}}}"#
    );
    effect(
        "GainLife",
        &format!(r#""amount":{{"kind":"CountObjects","args":{set}}},"players":{YOU}"#),
        9,
    )
}

/// CR 608.2c: both arrivals are the earlier instruction's moved set.
#[test]
fn an_arrival_is_the_moved_set() {
    let bf = r#""Battlefield""#;
    for (first, read) in [
        (exile(), gain(bf, "Exile", "Before", 0)),
        (exile(), gain("null", "Exile", "After", 0)),
        (mill(), gain("null", "Graveyard", "After", 0)),
        (mill(), gain(r#""Library""#, "Graveyard", "After", 0)),
    ] {
        let got = spell(&[first, read.clone()]).unwrap_or_else(|e| panic!("{read}: {e}"));
        assert!(got.contains("Moved(0)"), "{read}: {got}");
    }
}

/// CR 614.6: a move to another zone than the words name, a destroy (whose set keeps a permanent a
/// replacement sent elsewhere), another origin and an unknown result all refuse.
#[test]
fn an_arrival_no_such_move_makes_refuses() {
    for (first, read) in [
        (exile(), gain("null", "Graveyard", "Before", 0)),
        (exile(), gain(r#""Graveyard""#, "Exile", "Before", 0)),
        (mill(), gain("null", "Exile", "After", 0)),
        (mill(), gain(r#""Hand""#, "Graveyard", "After", 0)),
        (destroy(), gain("null", "Graveyard", "Before", 0)),
        (exile(), gain("null", "Exile", "Before", 5)),
    ] {
        let why = spell(&[first, read.clone()]).expect_err(&read);
        assert_eq!(why, "ObjectSet::TransitionWhere", "{read}");
    }
}

/// "You may mill three cards."
fn may_mill() -> String {
    format!(
        r#"{{"kind":"Optional","args":{{"decider":{{"kind":"AbilityController"}},"body":{{"instructions":[{}]}}}}}}"#,
        mill()
    )
}

/// "Choose `count` cards of `filter` in your graveyard", result `r`.
fn pick(count: &str, filter: &str, r: u32) -> String {
    let zone = format!(
        r#"{{"kind":"Zone","args":{{"filter":{filter},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"Graveyard"}}}}}}}}"#
    );
    effect(
        "ChooseObjects",
        &format!(
            r#""constraints":[],"count":{{"{count}":{{"kind":"Constant","args":1}}}},"objects":{zone},"player":{{"kind":"AbilityController"}}"#
        ),
        r,
    )
}

const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

fn other(ty: &str) -> String {
    format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"{ty}"}},{{"kind":"Not","args":{{"kind":"InSet","args":{{"kind":"Selected","args":0}}}}}}]}}"#
    )
}

/// "Put both into your hand."
fn both() -> String {
    effect(
        "Move",
        r#""destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"kind":"Union","args":[{"kind":"Selected","args":0},{"kind":"Selected","args":1}]},"qualifiers":[]"#,
        4_294_967_294,
    )
}

/// Known wrong, two moves instead of one (#6988): one shape lowers so, and any other pair of picks
/// moved together refuses.
#[test]
fn only_one_pair_of_returns_is_read_apart() {
    let ins = |first: String, count: &str, second: &str| {
        [first, pick(count, CREATURE, 0), pick("UpTo", &other(second), 1), both()]
    };
    spell(&ins(may_mill(), "UpTo", "Land")).expect("the one shape lowers");
    for bad in [
        ins(mill(), "UpTo", "Land"),
        ins(may_mill(), "Exactly", "Land"),
        ins(may_mill(), "UpTo", "Artifact"),
    ] {
        let why = spell(&bad).expect_err("another pair refuses");
        assert_eq!(why, "Operation::ChooseObjects");
    }
}
