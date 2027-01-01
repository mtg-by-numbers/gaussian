//! #2437: a choice over a non-object operand (a colour, a seat, a damage
//! amount, a creature type, a card name, a word) labels each option by what
//! it is, never `Choose N`, and an APNAP round's earlier picks (CR 101.4b)
//! show in the prompt.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::ask::{self, Cx};
use gx_web::board::{Def, Names};

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {s}"))
}

fn shown(src: &str) -> Value {
    let mut defs = BTreeMap::new();
    defs.insert(
        142,
        Def {
            name: "Stub Pick Bear".to_owned(),
            ..Def::default()
        },
    );
    let seats = vec!["You".to_owned(), "Seat 1".to_owned()];
    let cx = Cx {
        names: Names {
            defs: &defs,
            moves: &[],
        },
        seats: &seats,
        pool: &[],
    };
    parse(&ask::pending(&parse(src), &cx, 1, 1).json)
}

fn decision(operand: &str, ns: &[i64]) -> String {
    let opts: Vec<String> = ns
        .iter()
        .enumerate()
        .map(|(i, n)| format!(r#"{{"id": {i}, "act": "choose", "n": {n}}}"#))
        .collect();
    format!(
        r#"{{"kind": "choose", "topic": "plain", "operand": "{operand}",
            "answerer": 0, "tag": 1, "options": [{}]}}"#,
        opts.join(",")
    )
}

fn labels(v: &Value) -> Vec<String> {
    v.get("options")
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .filter_map(|o| o.get("label").and_then(Value::str).map(str::to_owned))
        .collect()
}

/// On main every one of these reads `Choose N`.
#[test]
fn no_operand_kind_reads_choose_n() {
    for (operand, ns) in [
        ("colour", vec![0, 3]),
        ("player", vec![0, 1]),
        ("damage", vec![0, 2]),
        ("type", vec![7]),
        ("name", vec![0]),
        ("word", vec![0, 1]),
    ] {
        let v = shown(&decision(operand, &ns));
        for l in labels(&v) {
            assert!(!l.starts_with("Choose "), "{operand}: {l:?}");
        }
    }
}

#[test]
fn colours_seats_and_amounts_are_named() {
    assert_eq!(
        labels(&shown(&decision("colour", &[0, 3]))),
        ["White", "Red", "Concede"]
    );
    assert_eq!(
        labels(&shown(&decision("player", &[0, 1]))),
        ["You", "Seat 1", "Concede"]
    );
    assert_eq!(
        labels(&shown(&decision("damage", &[2]))),
        ["2 damage", "Concede"]
    );
}

#[test]
fn the_rounds_earlier_picks_are_shown() {
    let v = shown(
        r#"{"kind": "choose", "topic": "permanent", "answerer": 1, "tag": 1,
            "picked": [{"o": 4, "card": 142, "own": 0, "ctl": 0}, {"o": 5, "own": 1, "ctl": 1}],
            "options": []}"#,
    );
    let prompt = v.get("prompt").and_then(Value::str).unwrap_or("");
    assert!(
        prompt.contains("Stub Pick Bear, a card"),
        "the picks are named: {prompt:?}"
    );
}

/// CR 101.4b, 701.38: how many votes an object or a word has is shown to the next voter.
#[test]
fn the_votes_so_far_are_shown() {
    let prompt = |fields: &str| {
        let v = shown(&format!(
            r#"{{"kind": "choose", "answerer": 1, "tag": 1, {fields}, "options": []}}"#
        ));
        let text = v.get("prompt").and_then(Value::str);
        text.unwrap_or("").to_owned()
    };
    let object = prompt(
        r#""topic": "permanent", "picked": [{"o": 4, "card": 142, "own": 0, "ctl": 0, "votes": 2}]"#,
    );
    assert!(object.contains("Stub Pick Bear, 2 votes"), "{object:?}");
    let word = prompt(r#""topic": "option", "votes": [2, 0]"#);
    assert!(word.ends_with("option by option: 2, 0)"), "{word:?}");
}

/// CR 510.1c: an amount of combat damage is asked for with the creature it goes to, its place in the division and what
/// was given before it. A division that starts anew asks for the first creature again and shows nothing given.
#[test]
fn an_amount_of_combat_damage_names_the_creature_it_goes_to() {
    let bear = |n: i64| format!(r#"{{"o": {n}, "card": 142, "own": 0, "ctl": 0}}"#);
    let ask = |about: &str, later: i64, given: &str| {
        let d = decision("damage", &[0, 2]);
        let more = format!(r#""about": {about}, "later": {later}, "given": [{given}], "options""#);
        shown(&d.replace("\"options\"", &more))
    };
    let first = ask(r#"{"o": 900, "own": 1, "ctl": 1}"#, 1, "");
    let second = ask(&bear(4), 0, r#"{"obj": {"o": 900, "own": 1, "ctl": 1}, "n": 3}"#);
    for (v, to, place) in [
        (&first, "a card", " to a card (1 of 2)"),
        (&second, "Stub Pick Bear", " to Stub Pick Bear (2 of 2; 3 to a card)"),
    ] {
        let named = [format!("0 damage to {to}"), format!("2 damage to {to}"), "Concede".to_owned()];
        assert_eq!(labels(v), named);
        let prompt = v.get("prompt").and_then(Value::str).unwrap_or("");
        assert!(prompt.ends_with(place), "{prompt:?}");
    }
}
