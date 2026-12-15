//! The becomes-a-target event's lowering (#2368; CR 603.2, 115.1, 601.2c):
//! `BecomesTarget { kind: SpellOrAbility, objects, by }` lowers to
//! `TriggerEvent::BecomesTarget`, and `ControllerOf(EventStackObject)` in its
//! body is the event's player. A spell-only or ability-only kind, an unknown
//! `by` form and an unknown key refuse by name, and `EventStackObject` outside
//! this trigger keeps its refusal.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const CONTROLLER_OF_STACK: &str = r#"{"kind":"Players","args":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventStackObject"}}}}"#;
const OBJECTS: &str = r#"{"kind":"AllOf","args":[{"kind":"Subtype","args":"Dragon"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
const OPPONENTS: &str = r#"{"kind":"Term","args":{"family":"SpellsAndAbilities","form":"ControlledByAPlayer","operands":[{"kind":"Players","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]}}"#;
const YOU: &str = r#"{"kind":"Term","args":{"family":"SpellsAndAbilities","form":"ControlledByAPlayer","operands":[{"kind":"Players","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}"#;
const ANY: &str = r#"{"kind":"Term","args":{"family":"SpellsAndAbilities","form":"AnySpellOrAbility","operands":[]}}"#;

/// A creature whose one trigger waits for `event` and deals 3 to `recipients`.
fn card(event: &str, recipients: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":["Dragon"],"mana_cost":[{{"Generic":2}}],"power_toughness":[4,4]}},"abilities":[{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"event":{event},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"DealDamage","args":{{"additional":[],"amount":{{"kind":"Constant","args":3}},"preventable":true,"recipients":{recipients},"rider":null,"source":{{"kind":"Source"}}}}}}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

fn becomes_target(kind: &str, by: &str, extra: &str) -> String {
    format!(r#"{{"BecomesTarget":{{"by":{by},"kind":"{kind}","objects":{OBJECTS}{extra}}}}}"#)
}

fn lowered(event: &str, recipients: &str) -> Result<Ability, String> {
    let c = lower::lower(&card(event, recipients))?;
    match c.abilities.into_iter().collect::<Vec<_>>().as_slice() {
        [a @ Ability::Triggered { .. }] => Ok(a.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// CR 603.2, 115.1: "a Dragon you control becomes the target of a spell or
/// ability an opponent controls" lowers with its object filter and `by`.
#[test]
fn a_becomes_target_event_lowers_with_its_objects_and_controller() {
    for (by, want) in [
        (OPPONENTS, PlayerSet::Opponents(PlayerRef::You)),
        (YOU, PlayerSet::One(PlayerRef::You)),
        (ANY, PlayerSet::All),
    ] {
        let Ok(Ability::Triggered { event, .. }) = lowered(
            &becomes_target("SpellOrAbility", by, ""),
            CONTROLLER_OF_STACK,
        ) else {
            panic!("the trigger lowers");
        };
        let TriggerEvent::BecomesTarget { objects, by } = event else {
            panic!("a becomes-target event, got {event:?}");
        };
        assert_eq!(by, want);
        assert!(
            format!("{objects:?}").contains("Dragon") || format!("{objects:?}").contains("Subtype")
        );
    }
}

/// CR 603.2, 608.2h: the controller of the targeting stack object is the
/// event's player in the body.
#[test]
fn the_controller_of_the_stack_object_is_the_event_player() {
    let a = lowered(
        &becomes_target("SpellOrAbility", OPPONENTS, ""),
        CONTROLLER_OF_STACK,
    )
    .expect("lowers");
    assert!(format!("{a:?}").contains("EventSubject"), "{a:?}");
}

/// The event stack object names a player only inside this trigger.
#[test]
fn the_event_stack_object_refuses_in_another_trigger() {
    let other = r#"{"Object":{"event":"Tapped","objects":{"kind":"Any"}}}"#;
    assert!(lowered(other, CONTROLLER_OF_STACK).is_err());
}

/// A spell-only or ability-only target, an unknown `by` and an unknown key
/// refuse by name, never lowered as a spell or ability of any kind.
#[test]
fn other_shapes_refuse_by_name() {
    for (kind, by, extra, why) in [
        ("Spell", OPPONENTS, "", "kind"),
        ("Ability", OPPONENTS, "", "kind"),
        ("SpellOrAbility", "null", "", "by"),
        ("SpellOrAbility", OPPONENTS, r#","extra":1"#, "extra"),
    ] {
        let r = lowered(&becomes_target(kind, by, extra), CONTROLLER_OF_STACK);
        let Err(e) = r else {
            panic!("{kind}/{why} lowered");
        };
        assert!(e.contains("becomes target"), "{why}: {e}");
    }
}

/// CR 603.2, 115.1: `WithPresentation(BecomesTarget)` with a target filter
/// naming `ControlledBy(One(ControllerOf(EventStackObject)))` lowers to `Relation::EventSubject`.
#[test]
fn becomes_target_announcement_reads_stack_controller_and_unwraps_presentation() {
    let ev = becomes_target("SpellOrAbility", OPPONENTS, "");
    let raw = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":["Dragon"],"mana_cost":[{{"Generic":3}}],"power_toughness":[4,4]}},"abilities":[{{"kind":"WithPresentation","args":{{"label":"L","reminder":false,"ability":{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"ControllerOf","args":{{"kind":"EventStackObject"}}}}}}}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},"event":{ev},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Destroy","args":{{"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}},"regeneration":true}}}}}}}}]}}}}}}}}}}]}}"#
    );
    let mut rec = card(&ev, CONTROLLER_OF_STACK);
    rec.card = json::parse(raw.as_bytes()).expect("card json");
    let c = lower::lower(&rec).expect("wrapped becomes-target lowers");
    let [Ability::Triggered { body, .. }] = c.abilities.as_slice() else { panic!() };
    assert!(format!("{:?}", body.targets[0].filter).contains("EventSubject"));
}
