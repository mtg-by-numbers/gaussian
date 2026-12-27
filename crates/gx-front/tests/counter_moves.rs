//! Counters of one kind moved from one object onto another lower to
//! `Effect::MoveCounters` (CR 122.5), and the counters of one kind an object has
//! or had, put on another, to an `AddCounters` of that many (CR 122.8). A move
//! that names no kind, a number the player picks and a set of objects refuse.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

const SOURCE: &str = r#"{"args":{"kind":"Source"},"kind":"One"}"#;
const PLUS: &str = r#"{"PowerToughness":[1,1]}"#;
const CREATURES: &str = r#"{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}"#;

/// The effects of an activated ability whose one instruction is `operation`.
fn lowered(operation: &str) -> Result<Vec<Effect>, String> {
    let text = format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"args":{{"operation":{operation},"result":4294967295}},"kind":"Effect"}}]}},
        "cost":{{"parts":[]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
        "origin":"Ordinary"}}}}"#
    );
    match ability::ability(&json(&text))? {
        Ability::Activated { body, .. } => Ok(body.effects),
        other => panic!("not an activated ability: {other:?}"),
    }
}

fn moves(actor: &str, amount: &str, from: &str, kind: &str) -> String {
    format!(
        r#"{{"kind":"MoveCounters","args":{{"actor":{{"args":{{"kind":"{actor}"}},"kind":"One"}},
        "amount":{amount},"from":{from},"kind":{kind},"to":{SOURCE}}}}}"#
    )
}

/// CR 122.5: one, every and a number of the counters of the kind named.
#[test]
fn a_move_of_one_kind_lowers() {
    for (amount, want) in [
        (r#""One""#, Some(Num::Fixed(1))),
        (r#""All""#, None),
        (r#"{"Exactly":{"args":2,"kind":"Constant"}}"#, Some(Num::Fixed(2))),
    ] {
        assert_eq!(
            lowered(&moves("AbilityController", amount, SOURCE, PLUS)),
            Ok(vec![Effect::MoveCounters {
                from: ObjRef::Source,
                to: ObjRef::Source,
                counter: Counter::PlusOne,
                count: want,
            }]),
            "{amount}"
        );
    }
}

/// What the op cannot do stays refused by name.
#[test]
fn other_moves_refuse() {
    let you = "AbilityController";
    for (op, want) in [
        (moves(you, r#""One""#, SOURCE, "null"), "shape:moved counter kind"),
        (moves(you, r#""AnyNumber""#, SOURCE, PLUS), "shape:moved counter amount"),
        (moves(you, r#""All""#, CREATURES, PLUS), "shape:moved counters' object"),
        (
            moves(you, r#""One""#, SOURCE, PLUS).replacen(
                r#"{"kind":"AbilityController"}"#,
                &format!(r#"{{"args":{},"kind":"ControllerOf"}}"#, r#"{"kind":"Source"}"#),
                1,
            ),
            "shape:counter mover",
        ),
        (moves("ActivePlayer", r#""One""#, SOURCE, PLUS), "PlayerRef::ActivePlayer"),
    ] {
        assert_eq!(lowered(&op), Err(want.to_owned()), "{op}");
    }
}

/// CR 122.8: as many of the kind as the object has, or had as it left.
#[test]
fn the_counters_an_object_has_put_on_another_lower() {
    let copy = |copies: &str, kind: &str| {
        format!(
            r#"{{"kind":"DuplicateCounters","args":{{"copies":"{copies}","kind":{kind},
            "from":{{"On":{{"args":{SOURCE},"kind":"Objects"}}}},"to":{{"args":{CREATURES},"kind":"Objects"}}}}}}"#
        )
    };
    let effects = lowered(&copy("All", PLUS)).expect("lowers");
    let [
        Effect::AddCounters {
            on: ObjSet::Zone { .. },
            counter: Counter::PlusOne,
            count: Num::Expr(e),
        },
    ] = effects.as_slice()
    else {
        panic!("{effects:?}");
    };
    assert_eq!(**e, Expr::CountersOn(Some(Counter::PlusOne), ObjRef::Source));
    for (op, want) in [
        (copy("One", "null"), "shape:counter copies"),
        (copy("One", PLUS), "shape:counter copies"),
    ] {
        assert_eq!(lowered(&op), Err(want.to_owned()), "{op}");
    }
    // "Its counters": each kind by its own number.
    let effects = lowered(&copy("All", "null")).expect("lowers");
    let [
        Effect::AddCounters {
            counter: Counter::EachKind,
            count: Num::Expr(e),
            ..
        },
    ] = effects.as_slice()
    else {
        panic!("{effects:?}");
    };
    assert_eq!(**e, Expr::CountersOn(None, ObjRef::Source));
}

/// CR 122.5: "all counters" with no kind named are every counter of every kind.
#[test]
fn a_move_of_every_kind_lowers() {
    let op = moves("AbilityController", r#""All""#, SOURCE, "null");
    assert_eq!(
        lowered(&op),
        Ok(vec![Effect::MoveCounters {
            from: ObjRef::Source,
            to: ObjRef::Source,
            counter: Counter::EachKind,
            count: None,
        }])
    );
}
