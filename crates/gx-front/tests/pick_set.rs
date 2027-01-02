//! Lowering for objects picked out of a set, by a player or at random, and the
//! reads of the picks after it (CR 608.2c, 608.2d).

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Destination, Effect, KEPT, Pick, PickRule, Share};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::players::Seats;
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
    let each = |types: &str| rule(&format!(r#"{{"OneForEachCardType":"{types}"}}"#));
    assert_eq!(each("All"), Ok(Some(PickRule::OneOfEachCardType)));
    assert_eq!(each("Permanent"), Ok(Some(PickRule::OneOfEachPermanentType)));
    assert!(each("Nonland").is_err());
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

fn each(ins: &str, players: &str) -> String {
    format!(r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"players":{{"kind":"{players}"}},"body":{{"instructions":[{ins}]}}}}}}"#)
}

/// CR 101.4, 701.21a: a pick alone in a loop over every player is one pick, made by each; what all of
/// them left is one set, sacrificed at one time.
#[test]
fn a_pick_by_each_player_is_one_kept_set() {
    let of_each = cards("Graveyard").replace(YOU, r#"{"kind":"Bound","args":0}"#);
    let one = choose(r#""AnyNumber""#, &of_each, "[]").replace(YOU, r#"{"kind":"Bound","args":0}"#);
    let rest = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Sacrifice","args":{
        "players":{"kind":"All"},"objects":{"kind":"Unselected","args":0}}}}}"#;
    let e = lower(&[each(&one, "All"), rest.into()]).expect("lowers");
    let x = pick(&e[0]);
    assert_eq!((x.by, x.each), (PlayerRef::Bound(0), Some((Seats::All, 0))));
    let left = x.rest.expect("read after it");
    assert_eq!(
        e[1..],
        [Effect::Sacrifice {
            players: PlayerSet::All,
            set: ObjSet::Moved(left),
            one: false
        }]
    );
    // CR 101.4: "and exiles the rest", by each in a second loop, is one move.
    let moved = to_hand(r#"{"kind":"Unselected","args":0}"#);
    let e = lower(&[each(&one, "All"), each(&moved, "All")]).expect("lowers");
    assert_eq!(e[1..], [Effect::Move(ObjSet::Moved(left), Destination::Hand)]);
}

/// CR 608.2d: "a creature card and/or a land card" as the one step of a selection is one pick of up to
/// one of each kind, kept as one set. One of each number has to be chosen: that is read of a count of as
/// many as there are, and refused of "up to".
#[test]
fn a_step_of_one_for_each_kind_is_one_pick_of_two_sets() {
    let counted = |kinds: &str, n: u8, count: &str| {
        let from = cards("Hand");
        lower(&[format!(
            r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"WithSelections","args":{{
                "steps":[{{"binding":0,"chooser":{{"Players":{{"kind":"One","args":{YOU}}}}},
                    "constraints":[{{"OneForEach":[{kinds}]}}],
                    "count":{{"{count}":{{"kind":"Constant","args":{n}}}}},"objects":{from}}}],
                "action":{{"kind":"Move","args":{{"objects":{{"kind":"Prepared","args":0}},
                    "destination":{{"OwnersHand":{{}}}}}}}}}}}}}}}}"#
        )])
    };
    let of = |kinds: &str, n: u8| counted(kinds, n, "UpTo");
    let two = r#"{"kind":"CardType","args":"Creature"},{"kind":"CardType","args":"Land"}"#;
    let e = of(two, 2).expect("lowers");
    let x = pick(&e[0]);
    assert_eq!((&x.n, x.up_to, x.also.len()), (&Some(Value::Fixed(1)), true, 1));
    assert_eq!(e[1..], [Effect::Move(ObjSet::Moved(x.keep), Destination::Hand)]);
    assert!(of(two, 3).is_err(), "three of two kinds");
    let one = r#"{"kind":"Property","args":{"property":"ManaValue","test":{"kind":"Compare","args":{
        "comparison":"Equal","value":{"kind":"Constant","args":1}}}}}"#;
    assert_eq!(of(one, 1).expect_err("refused"), "shape:pick for each number");
    let e = counted(&format!("{one},{one}"), 2, "AsManyAsCan").expect("lowers");
    let x = pick(&e[0]);
    assert_eq!((&x.n, x.up_to, x.also.len()), (&Some(Value::Fixed(1)), false, 1));
}

/// Permanents on the battlefield that pass `filter`.
fn there(filter: &str) -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"kind":"Permanent","filter":{filter},"scope":{{"Shared":"Battlefield"}}}}}}"#
    )
}

const LAND: &str = r#"{"kind":"CardType","args":"Land"}"#;
const ARTIFACT: &str = r#"{"kind":"CardType","args":"Artifact"}"#;

/// CR 608.2d: one of each kind there is may be the same object, and the rest is out of all that was offered.
#[test]
fn one_of_each_kind_may_be_one_object_for_several() {
    let count = r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#;
    let kinds = r#"[{"OneForEach":[{"kind":"Subtype","args":"Island"},{"kind":"Subtype","args":"Swamp"}]}]"#;
    let pick_of = |read: &str| {
        let e = lower(&[choose(count, &there(LAND), kinds), to_hand(read)]).expect("lowers");
        pick(&e[0]).clone()
    };
    let x = pick_of(SELECTED);
    assert_eq!((x.also.len(), x.share, x.up_to), (1, Share::Again, false));
    assert_eq!((x.whole, x.rest), (None, None));
    let x = pick_of(r#"{"kind":"Unselected","args":0}"#);
    assert!(x.rest.is_some() && x.whole.is_some_and(|w| w != x.from));
}

/// CR 608.2d, 609.3, 701.21a: two sacrifices at once are one pick, each object given up once; three are refused.
#[test]
fn two_sacrifices_at_once_are_one_pick() {
    let give = |f: &str| {
        format!(
            r#"{{"kind":"Sacrifice","args":{{"players":{{"kind":"One","args":{YOU}}},
                "choose":{{"Exactly":{{"kind":"Constant","args":1}}}},"objects":{}}}}}"#,
            there(f)
        )
    };
    let both = |l: &[&str]| {
        let l: Vec<_> = l.iter().map(|f| give(f)).collect();
        format!(
            r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Together","args":[{}]}}}}}}"#,
            l.join(",")
        )
    };
    let e = lower(&[both(&[ARTIFACT, LAND])]).expect("lowers");
    let x = pick(&e[0]);
    assert_eq!((x.by, x.also.len(), x.share), (PlayerRef::You, 1, Share::Most));
    let set = ObjSet::Moved(x.keep);
    let given = Effect::Sacrifice { players: PlayerSet::All, set, one: false };
    assert_eq!(e[1..], [given]);
    assert_eq!(lower(&[both(&[ARTIFACT, LAND, ARTIFACT])]), Err("Operation::Together".into()));
}
