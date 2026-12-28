//! Lowering for objects picked out of a set, by a player or at random, and the
//! reads of the picks after it (CR 608.2c, 608.2d).

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Destination, Effect, KEPT, Pick, PickRule};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Prop, Zone};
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
        choose(r#""AnyNumber""#, &cards("Hand"), r#"["NamedAfterOneEach"]"#),
        to_hand(SELECTED),
    ]);
    assert_eq!(
        names.expect_err("names"),
        "SelectionConstraint::NamedAfterOneEach"
    );
    let named = cards("Graveyard").replace(r#""kind":"CardType","args":"Creature""#, r#""kind":"Name","args":"Stub""#);
    let by_name = lower(&[choose(r#""AnyNumber""#, &named, "[]"), to_hand(SELECTED)]);
    assert_eq!(by_name.expect_err("a card name"), "shape:pick name");
}

/// CR 608.2d: what holds for all the picks together is the pick's rule; one the engine has no rule
/// for, or a second one, keeps the refusal.
#[test]
fn a_constraint_on_all_the_picks_is_the_rule_of_the_pick() {
    let total = |cmp: &str| {
        format!(
            r#"{{"TotalProperty":{{"property":"ManaValue","comparison":"{cmp}",
                "amount":{{"kind":"Constant","args":4}}}}}}"#
        )
    };
    let rule = |constraints: &str| {
        lower(&[
            choose(r#""AnyNumber""#, &cards("Graveyard"), &format!("[{constraints}]")),
            to_hand(SELECTED),
        ])
        .map(|e| pick(&e[0]).rule.clone())
    };
    let power = r#"{"DifferentProperty":"Power"}"#;
    assert_eq!(rule(""), Ok(None));
    assert_eq!(rule(power), Ok(Some(PickRule::Different(Prop::Power))));
    assert_eq!(rule(r#""DifferentNames""#), Ok(Some(PickRule::DifferentNames)));
    let four = PickRule::TotalAtMost(Prop::ManaValue, Value::Fixed(4));
    assert_eq!(rule(&total("LessOrEqual")), Ok(Some(four)));
    assert!(rule(&total("GreaterOrEqual")).is_err());
    assert!(rule(&format!(r#"{power},"DifferentNames""#)).is_err());
    assert!(rule(&format!(r#""AtRandom",{power}"#)).is_err());
}

/// CR 400.7, 608.2c: "that card", if it is still in exile, is one of the picks that is there; a
/// pick that has to be in another zone is refused.
#[test]
fn a_pick_still_in_exile_is_a_test_of_the_kept_set() {
    let still = |zone: &str| {
        let ins = [
            choose(r#""AnyNumber""#, &cards("Graveyard"), "[]"),
            to_hand(&format!(
                r#"{{"kind":"InZone","args":{{"objects":{SELECTED},"zone":"{zone}"}}}}"#
            )),
        ];
        lower(&ins)
    };
    let set = ObjSet::MovedWhere(KEPT, Box::new(Filter::Zone(Zone::Exile)));
    let e = still("Exile").expect("lowers");
    assert_eq!(e[1..], [Effect::Move(set, Destination::Hand)]);
    assert!(still("Graveyard").is_err());
}
