//! "Return another target artifact card from your graveyard to your hand", on
//! a trigger whose event is the source's own move to the graveyard: the
//! target filter's "not the card this became" lowers to `ObjRef::SourceCard`
//! (CR 400.7e, 603.6c) only there, and the same query anywhere else keeps its
//! kind refusal.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::TargetKind;
use gx_ir::filter::{CardType, Filter, ObjRef, Relation, Zone};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The target: an artifact card in your graveyard that is not the card the
/// source became there.
const TARGET: &str = r#"{"chooser":null,"constraints":[],
    "count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,
    "filter":{"kind":"AllOf","args":[
      {"kind":"CardType","args":"Artifact"},
      {"kind":"InZone","args":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
        "zone":"Graveyard"}}},
      {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Query","args":{
        "index":0,"objects":{"kind":"InZone","args":{"objects":{"kind":"One","args":{"kind":"EventDestination"}},
          "zone":"Graveyard"}}}}}}]},
    "kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}"#;

/// "Return it to its owner's hand": the body moves the target back.
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"result":4294967295,
    "operation":{"kind":"Move","args":{
      "destination":{"OwnersHand":{"counters":[],"states":[]}},
      "objects":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}},
      "qualifiers":[]}}}}]}"#;

/// The source's own move to the graveyard (CR 603.6c, 603.10a).
const DIES: &str = r#"{"ZoneChange":{"from":"Battlefield",
    "objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Graveyard"}}"#;

/// An upkeep trigger: its event moves no source anywhere.
const UPKEEP: &str = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
    "point":"UpkeepBegins"}}"#;

/// The trigger with [`TARGET`] and `event`.
fn triggered(event: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[{TARGET}]}},"body":{BODY},"event":{event}}}}}"#
    ))
}

/// The filter "artifact card in your graveyard, not the card this became".
fn expected() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::AllOf(vec![
            Filter::Zone(Zone::Graveyard),
            Filter::Owner(Relation::You),
        ]),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::SourceCard))),
    ])
}

/// CR 400.7e, 603.6c: in a trigger on the source's own zone change, "not the
/// card this became" is the source's card, not the object it was.
#[test]
fn a_self_zone_change_target_names_the_sources_card() {
    let Ok(Ability::Triggered { event, body }) = ability::ability(&triggered(DIES)) else {
        panic!("the trigger lowers");
    };
    let [target] = body.targets.as_slice() else {
        panic!("one target, got {:?}", body.targets);
    };
    assert_eq!(target.kind, TargetKind::Object(Zone::Graveyard));
    assert_eq!(target.filter, expected());
    assert_eq!(
        event,
        gx_ir::ability::TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        }
    );
}

/// CR 400.7: the same query outside a trigger on the source's own move
/// refuses exactly as it did, by its kind.
#[test]
fn the_query_elsewhere_keeps_its_refusal() {
    assert_eq!(
        ability::ability(&triggered(UPKEEP)).err(),
        Some("ObjectRef::Query".to_owned())
    );
}

/// CR 400.7e: "another creature card" written as "not the source" is, on a trigger of the source leaving
/// the battlefield, not the card it became either; on its entry the source is itself.
#[test]
fn another_card_on_a_leaves_trigger_is_not_the_sources_own() {
    let query = TARGET.find(r#"{"kind":"Query""#).expect("the sample has the query");
    let target = format!(r#"{}{{"kind":"Source"}}}}}}]}}{}"#, &TARGET[..query], {
        let after = TARGET.find("\n    \"kind\":{\"Object\"").expect("the target's kind");
        &TARGET[after - 1..]
    });
    let of = |event: &str| {
        let x = json(&format!(
            r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[{target}]}},"body":{BODY},"event":{event}}}}}"#
        ));
        let Ok(Ability::Triggered { body, .. }) = ability::ability(&x) else {
            panic!("the trigger lowers");
        };
        body.targets[0].filter.clone()
    };
    let own = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
    let leaves = format!(r#"{{"Object":{{"event":"LeavesBattlefield","objects":{own}}}}}"#);
    let enters = format!(r#"{{"ZoneChange":{{"objects":{own},"to":"Battlefield"}}}}"#);
    let not = |o| Filter::Not(Box::new(Filter::SameObject(o)));
    let parts = |f: Filter| match f {
        Filter::AllOf(p) => p,
        f => panic!("a filter of parts, got {f:?}"),
    };
    assert_eq!(of(DIES), expected());
    assert_eq!(of(&leaves), expected());
    assert!(parts(of(&enters)).contains(&not(ObjRef::Source)));
}

/// CR 603.6c, 603.6a: "from anywhere other than the battlefield" is a move from anywhere of an object that
/// was in none of the named zones; a move to any zone but a graveyard or the battlefield, and one that
/// names no zone, are refused.
#[test]
fn a_move_from_elsewhere_names_the_zones_it_does_not_come_from() {
    let ev = |to: &str, except: &str| {
        ability::trigger_event(&json(&format!(
            r#"{{"ZoneChangeFromElsewhere":{{"except":[{except}],"objects":{{"kind":"CardType","args":"Creature"}},"to":"{to}"}}}}"#
        )))
    };
    let not = |z| Filter::Not(Box::new(Filter::Zone(z)));
    let Ok(TriggerEvent::ZoneChange { from, to, objects }) =
        ev("Graveyard", r#""Battlefield","Library""#)
    else {
        panic!("the event lowers");
    };
    assert_eq!((from, to), (None, Zone::Graveyard));
    assert_eq!(
        objects,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            not(Zone::Battlefield),
            not(Zone::Library),
        ])
    );
    assert!(ev("Hand", r#""Battlefield""#).is_err());
    assert!(ev("Graveyard", "").is_err());
}
