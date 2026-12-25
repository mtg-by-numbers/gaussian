//! Lowering for objects picked out of a set, by a player or at random, and the
//! reads of the picks after it (CR 608.2c, 608.2d).

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Destination, Effect, KEPT, Pick};
use gx_ir::filter::{ObjSet, PlayerRef, Zone};
use gx_ir::value::Value;

const YOU: &str = r#"{"kind":"AbilityController"}"#;

fn cards(zone: &str) -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"kind":"Card","filter":{{"kind":"CardType","args":"Creature"}},
            "scope":{{"Players":{{"zone":"{zone}","players":{{"kind":"One","args":{YOU}}}}}}}}}}}"#
    )
}

fn choose(count: &str, objects: &str, constraints: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{
            "player":{YOU},"count":{count},"objects":{objects},"constraints":{constraints}}}}}}}}}"#
    )
}

fn to_hand(objects: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Move","args":{{
            "objects":{objects},"destination":{{"OwnersHand":{{}}}}}}}}}}}}"#
    )
}

fn lower(ins: &[String]) -> Result<Vec<Effect>, String> {
    let body = format!(r#"{{"instructions":[{}]}}"#, ins.join(","));
    let v = parse(body.as_bytes()).expect("sample JSON parses");
    ability::body(Some(&v), Vec::new()).map(|b| b.effects)
}

const SELECTED: &str = r#"{"kind":"Selected","args":0}"#;

fn pick(e: &Effect) -> &Pick {
    match e {
        Effect::Pick(x) => x,
        e => panic!("not a pick: {e:?}"),
    }
}

/// CR 608.2c: the picks are one kept set, and the move reads it.
#[test]
fn any_number_picked_from_a_hand_is_one_list() {
    let e = lower(&[
        choose(r#""AnyNumber""#, &cards("Hand"), "[]"),
        to_hand(SELECTED),
    ])
    .expect("lowers");
    let x = pick(&e[0]);
    assert_eq!((x.by, x.keep, x.rest), (PlayerRef::You, KEPT, None));
    assert_eq!((&x.n, x.up_to, x.at_random), (&None, true, false));
    assert!(matches!(&x.from, ObjSet::Zone { zone: Zone::Hand, .. }));
    assert_eq!(
        e[1..],
        [Effect::Move(ObjSet::Moved(KEPT), Destination::Hand)]
    );
}

/// CR 608.2c: what was offered and not picked is kept only when it is read.
#[test]
fn the_rest_is_kept_when_it_is_read() {
    let count = r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#;
    let e = lower(&[
        choose(count, &cards("Graveyard"), r#"["AtRandom"]"#),
        to_hand(r#"{"kind":"Unselected","args":0}"#),
    ])
    .expect("lowers");
    let x = pick(&e[0]);
    assert_eq!((&x.n, x.up_to), (&Some(Value::Fixed(2)), false));
    assert!(x.at_random);
    assert_eq!(x.rest, Some(KEPT + 64));
    assert_eq!(
        e[1..],
        [Effect::Move(ObjSet::Moved(KEPT + 64), Destination::Hand)]
    );
}

/// A library is a search and another constraint its own rule: both stay refused.
#[test]
fn a_library_and_another_constraint_are_refused() {
    let library = lower(&[
        choose(r#""AnyNumber""#, &cards("Library"), "[]"),
        to_hand(SELECTED),
    ]);
    assert_eq!(library.expect_err("a library"), "shape:pick set");
    let names = lower(&[
        choose(r#""AnyNumber""#, &cards("Hand"), r#"["DifferentNames"]"#),
        to_hand(SELECTED),
    ]);
    assert_eq!(
        names.expect_err("names"),
        "SelectionConstraint::DifferentNames"
    );
    let named = cards("Graveyard").replace(r#""kind":"CardType","args":"Creature""#, r#""kind":"Name","args":"Stub""#);
    let by_name = lower(&[choose(r#""AnyNumber""#, &named, "[]"), to_hand(SELECTED)]);
    assert_eq!(by_name.expect_err("a card name"), "shape:pick name");
}
