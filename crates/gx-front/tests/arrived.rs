//! "Exiled this way" and "put into a graveyard this way" (`lower::arrived`; CR 608.2c, 614.6): the
//! release writes the objects that reached a zone as `TransitionWhere { from, to, phase, result }`.
//! One that names an earlier move to exile or an earlier mill is that instruction's moved set; every
//! other keeps its refusal. Also picks one after the other and their one move (`lower::pick_together`).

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

/// CR 608.2c, 614.6: both arrivals are the earlier instruction's moved set; a milled card is
/// found in any public zone (CR 701.17c), so its read names the graveyard.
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
        let want = if read.contains("Graveyard") {
            "MovedWhere(0, AllOf([Zone(Graveyard), Any]))"
        } else {
            "Moved(0)"
        };
        assert!(got.contains(want), "{read}: {got}");
    }
}

/// CR 614.6, 701.8a: of what was destroyed, only what went to a graveyard counts, not a permanent a
/// replacement sent elsewhere.
#[test]
fn what_was_destroyed_counts_only_in_a_graveyard() {
    let got = spell(&[destroy(), gain("null", "Graveyard", "Before", 0)]).expect("lowers");
    assert!(got.contains("Count(MovedWhere(0, Zone(Graveyard)))"), "{got}");
}

/// CR 614.6: a move to another zone than the words name, another origin and an unknown result all
/// refuse.
#[test]
fn an_arrival_no_such_move_makes_refuses() {
    for (first, read) in [
        (exile(), gain("null", "Graveyard", "Before", 0)),
        (exile(), gain(r#""Graveyard""#, "Exile", "Before", 0)),
        (mill(), gain("null", "Exile", "After", 0)),
        (mill(), gain(r#""Hand""#, "Graveyard", "After", 0)),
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

/// Two picks and then one move of both are one effect (CR 608.2c, 608.2d), whatever the counts and
/// kinds; the later pick's "another" part is the effect's own and not in its filter.
#[test]
fn picks_moved_together_are_one_effect() {
    for (first, count, second) in [
        (may_mill(), "UpTo", "Land"),
        (mill(), "AsManyAsCan", "Land"),
        (mill(), "UpTo", "Artifact"),
    ] {
        let ins = [first, pick(count, CREATURE, 0), pick(count, &other(second), 1), both()];
        let got = spell(&ins).unwrap_or_else(|e| panic!("{count} {second}: {e}"));
        assert_eq!(got.matches("ChooseCardsTogether([").count(), 1, "{got}");
        assert_eq!(got.matches("ChooseCards {").count(), 2, "{got}");
        assert_eq!(got.matches("to: Some(Hand)").count(), 2, "{got}");
        assert!(!got.contains("Not("), "{got}");
    }
}

/// A later pick that may name the earlier card again is one `Effect::Pick` each; a move of the
/// picks in another order and a pick after the move keep the refusal.
#[test]
fn picks_that_are_not_one_move_are_plain_picks_or_refuse() {
    let swapped = both().replace(
        r#"{"kind":"Selected","args":0},{"kind":"Selected","args":1}"#,
        r#"{"kind":"Selected","args":1},{"kind":"Selected","args":0}"#,
    );
    let land = r#"{"kind":"CardType","args":"Land"}"#;
    let ins = [pick("UpTo", CREATURE, 0), pick("UpTo", land, 1), both()];
    let got = spell(&ins).expect("two picks and a move");
    assert_eq!(got.matches("Pick(Pick {").count(), 2, "{got}");
    for ins in [
        [pick("UpTo", CREATURE, 0), pick("UpTo", &other("Land"), 1), swapped],
        [pick("UpTo", CREATURE, 0), both(), pick("UpTo", &other("Land"), 1)],
    ] {
        assert!(spell(&ins).is_err());
    }
}
