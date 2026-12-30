//! Counters of one kind moved from one object onto another lower to
//! `Effect::MoveCounters` (CR 122.5), and the counters of one kind an object has
//! or had, put on another, to an `AddCounters` of that many (CR 122.8). A move
//! of one counter that names no kind, and one more of a kind that is there, let the player pick
//! it (`Effect::PickedCounter`, CR 608.2d), and a move of any number lets the player pick how many
//! (`Effect::PickedCounters`). A number shared out among any number of objects is
//! `Effect::SharedCounters`; a fixed number of a set of objects refuses.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, CounterAct, CounterHolder, Effect, PickedCounter};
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

/// CR 122.5, 107.1: any number of the kind named, or of each kind, from one object or a set.
#[test]
fn a_move_of_any_number_is_picked() {
    for (from, kind) in [(SOURCE, PLUS), (SOURCE, "null"), (CREATURES, PLUS)] {
        let got = lowered(&moves("AbilityController", r#""AnyNumber""#, from, kind));
        let Ok([Effect::PickedCounters(x)]) = got.as_deref() else {
            panic!("{got:?}");
        };
        assert_eq!(x.kind, (kind == PLUS).then_some(Counter::PlusOne));
        assert_eq!(x.from == ObjSet::One(ObjRef::Source), from == SOURCE);
        assert_eq!((&x.to, &x.most), (&Some(ObjSet::One(ObjRef::Source)), &None));
    }
}

/// CR 608.2d: a number of counters shared out among any number of objects, one of them named or not; among a
/// fixed number of objects it refuses.
#[test]
fn a_number_shared_among_any_number_lowers() {
    let shared = |any: bool, required: &str| {
        lowered(&format!(
            r#"{{"kind":"DistributeCounters","args":{{"amount":{{"args":4,"kind":"Constant"}},"any_number":{any},
            "kind":{PLUS},"objects":{CREATURES},"required":{required}}}}}"#
        ))
    };
    for (required, always) in [("null", None), (SOURCE, Some(ObjRef::Source))] {
        let got = shared(true, required);
        let Ok([Effect::SharedCounters(x)]) = got.as_deref() else {
            panic!("{got:?}");
        };
        assert_eq!((x.kind, &x.total, x.always), (Counter::PlusOne, &Num::Fixed(4), always));
        assert!(matches!(x.on, ObjSet::Zone { .. }), "{:?}", x.on);
    }
    for got in [shared(false, "null"), shared(true, CREATURES)] {
        assert_eq!(got, Err("shape:shared counters".to_owned()));
    }
}

/// What the op cannot do stays refused by name.
#[test]
fn other_moves_refuse() {
    let you = "AbilityController";
    for (op, want) in [
        (moves(you, r#"{"Exactly":{"args":2,"kind":"Constant"}}"#, SOURCE, "null"), "shape:moved counter kind"),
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
        (copy("One", "null"), "shape:counter copies elsewhere"),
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

/// CR 122.1, 122.5, 608.2d: one counter of no named kind is of a kind the player picks; "one of
/// each kind" picks nothing.
#[test]
fn one_counter_of_no_named_kind_is_picked() {
    let on = CounterHolder::Object(ObjRef::Source);
    let picked = |act| Ok(vec![Effect::PickedCounter(PickedCounter { on, act })]);
    let op = moves("AbilityController", r#""One""#, SOURCE, "null");
    assert_eq!(lowered(&op), picked(CounterAct::Move(ObjRef::Source)));
    let copy = |copies: &str| {
        format!(
            r#"{{"kind":"DuplicateCounters","args":{{"copies":"{copies}","kind":null,
            "from":{{"On":{{"args":{SOURCE},"kind":"Objects"}}}},"to":{{"args":{SOURCE},"kind":"Objects"}}}}}}"#
        )
    };
    assert_eq!(lowered(&copy("One")), picked(CounterAct::Another));
    assert_eq!(
        lowered(&copy("OneOfEachKind")),
        Ok(vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Source),
            counter: Counter::EachKind,
            count: Num::Fixed(1),
        }])
    );
}

/// CR 122.1, 608.2d: `PutChosenCounters` lowers `OneOf` to a per-object choice among counter kinds
/// and `OnePerColor` to `Effect::PutCountersPerColour`; other choice variants stay refused by name.
#[test]
fn put_chosen_counters_lowers_one_of_and_one_per_color() {
    let one_of = format!(
        r#"{{"kind":"PutChosenCounters","args":{{"choice":{{"OneOf":[{{"Named":"ReachCounter"}},{{"Named":"TrampleCounter"}}]}},"objects":{CREATURES}}}}}"#
    );
    let got = lowered(&one_of).expect("OneOf lowers");
    let [Effect::ForEachObject(loop_eff)] = got.as_slice() else {
        panic!("expected ForEachObject: {got:?}");
    };
    assert!(matches!(loop_eff.set, ObjSet::Zone { .. }));
    assert!(matches!(loop_eff.body.as_slice(), [Effect::ChooseAmong(arms)] if arms.len() == 2));

    let per_colour = format!(
        r#"{{"kind":"PutChosenCounters","args":{{"choice":{{"OnePerColor":{PLUS}}},"objects":{CREATURES}}}}}"#
    );
    let got = lowered(&per_colour).expect("OnePerColor lowers");
    let [
        Effect::PutCountersPerColour {
            on: ObjSet::Zone { .. },
            counter: Counter::PlusOne,
        },
    ] = got.as_slice()
    else {
        panic!("expected PutCountersPerColour: {got:?}");
    };

    let random = format!(
        r#"{{"kind":"PutChosenCounters","args":{{"choice":{{"RandomMissing":[{PLUS}]}},"objects":{SOURCE}}}}}"#
    );
    assert_eq!(
        lowered(&random),
        Err("CounterChoice::RandomMissing".to_owned())
    );
}
