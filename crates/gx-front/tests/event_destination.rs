//! "Return that card", the object another object's move made, in a trigger of
//! that move (CR 400.7, 400.7e, 603.6c, 603.10a): the query for the one object
//! the event's subject became in the zone it moved to lowers to
//! `ObjRef::EventDestination`, which the compiler reads with `FOLLOW`.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// "Return it to the battlefield under your control": the card the event's
/// subject became in `zone`.
fn body(zone: &str) -> String {
    format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,
    "operation":{{"kind":"Move","args":{{
      "destination":{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[],"tapped":false}},
        "controller":{{"Player":{{"kind":"AbilityController"}}}}}}}},
      "objects":{{"kind":"One","args":{{"kind":"Query","args":{{"index":0,"objects":{{"kind":"InZone","args":{{
        "zone":"{zone}","objects":{{"kind":"One","args":{{"kind":"EventDestination"}}}}}}}}}}}}}},
      "qualifiers":[]}}}}}}}}]}}"#
    )
}

/// The subject's move: the host an Aura is attached to, or the source.
fn event(who: &str, from: &str, to: &str) -> String {
    format!(r#"{{"ZoneChange":{{"from":{from},"objects":{who},"to":"{to}"}}}}"#)
}

const HOST: &str =
    r#"{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}"#;
const SELF: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
const BF: &str = r#""Battlefield""#;

fn lower(ev: &str, zone: &str) -> Result<Ability, String> {
    ability::ability(&json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[]}},"body":{},"event":{ev}}}}}"#,
        body(zone)
    )))
}

/// The one effect of a lowered trigger.
fn effect(a: Result<Ability, String>) -> Effect {
    let Ok(Ability::Triggered { body, .. }) = a else {
        panic!("the trigger lowers: {a:?}");
    };
    let [e] = body.effects.as_slice() else {
        panic!("one effect: {:?}", body.effects);
    };
    e.clone()
}

fn moved(e: &Effect) -> String {
    format!("{e:?}")
}

/// CR 400.7e, 603.6c: another object's move to the graveyard names the card
/// the subject became there.
#[test]
fn the_card_another_object_became_lowers_to_the_event_destination() {
    for to in ["Graveyard", "Exile"] {
        let e = effect(lower(&event(HOST, BF, to), to));
        assert!(moved(&e).contains("One(EventDestination)"), "{to}: {e:?}");
    }
}

/// CR 400.7e: the same event of the source itself still names the source's
/// own card.
#[test]
fn the_sources_own_move_keeps_its_lowering() {
    let e = effect(lower(&event(SELF, BF, "Graveyard"), "Graveyard"));
    assert!(moved(&e).contains("One(SourceBecame)"), "{e:?}");
}

/// CR 400.7: the query names the zone the event moved to; of another zone it is asked whether the
/// card is there. A move to a hidden zone, and a move from anywhere but the battlefield keep the
/// refusal.
#[test]
fn a_zone_the_event_did_not_move_to_is_asked_or_refused() {
    let why = Some("ObjectRef::Query".to_owned());
    let asked = moved(&effect(lower(&event(HOST, BF, "Graveyard"), "Exile")));
    let test = "Is(EventDestination, Zone(Exile))";
    assert!(asked.starts_with("If") && asked.contains(test), "{asked}");
    assert!(lower(&event(HOST, BF, "Hand"), "Hand").is_err());
    assert_eq!(
        lower(&event(HOST, r#""Hand""#, "Graveyard"), "Graveyard").err(),
        why
    );
}

/// CR 701.21a, 400.7e: a sacrifice moves the permanent to its owner's graveyard, so the card it
/// became there is named as after any other move; the source's own sacrifice names the source's.
#[test]
fn the_card_a_sacrificed_permanent_became_lowers_as_after_its_move() {
    let sacrificed = |who: &str| {
        format!(
            r#"{{"Player":{{"event":"Sacrifices","objects":{who},
            "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}"#
        )
    };
    let other = r#"{"kind":"Not","args":{"kind":"Token"}}"#;
    for (who, want) in [(other, "One(EventDestination)"), (SELF, "One(SourceBecame)")] {
        let e = effect(lower(&sacrificed(who), "Graveyard"));
        assert!(moved(&e).contains(want), "{who}: {e:?}");
    }
    // Of another zone it is asked whether the card is there, as after any other move.
    let asked = moved(&effect(lower(&sacrificed(other), "Exile")));
    assert!(asked.contains("Is(EventDestination, Zone(Exile))"), "{asked}");
}

/// CR 603.6c, 603.10: "a copy of that card", in a trigger of a move to a graveyard from anywhere,
/// is of the card as it is there; the trigger does not look back.
#[test]
fn a_copy_of_the_card_put_into_a_graveyard_is_of_the_event_subject() {
    let trigger = format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[]}},"event":{},"body":{{"instructions":[
        {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"CreateContinuousEffect","args":{{
          "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
          "changes":[{{"kind":"CopyOf","args":{{"exceptions":[],"object":{{"kind":"Query","args":{{"index":0,
            "objects":{{"kind":"InZone","args":{{"zone":"Graveyard",
              "objects":{{"kind":"One","args":{{"kind":"EventDestination"}}}}}}}}}}}}}}}}],
          "duration":"Indefinite","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}]}}}}}}"#,
        event(r#"{"kind":"Not","args":{"kind":"Token"}}"#, "null", "Graveyard")
    );
    let e = effect(ability::ability(&json(&trigger)));
    assert!(moved(&e).contains("CopyOf(EventSubject"), "{e:?}");
}
