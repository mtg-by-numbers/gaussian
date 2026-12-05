//! The countered-spell event's lowering (CORE-5; CR 701.6a, 603.10e):
//! `Object { event: Countered, objects: Cast { by, from: null } }` lowers to
//! `TriggerEvent::Countered` with `by` as the players and any spell; a `from`
//! zone, an unset `by`, or a spell that is itself the source refuses by shape.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// An enchantment whose one trigger waits for `event` and draws a card.
fn card(event: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}]}}"#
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
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The object event with this `objects` member.
fn countered(objects: &str) -> String {
    format!(r#"{{"Object":{{"event":"Countered","objects":{objects}}}}}"#)
}

fn cast(by: &str, from: &str) -> String {
    format!(r#"{{"kind":"Cast","args":{{"by":{by},"from":{from}}}}}"#)
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OTHERS: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// CR 701.6a: "whenever a spell you've cast is countered" and the same for
/// another player's spells.
#[test]
fn a_cast_spell_countered_lowers_with_its_caster() {
    assert_eq!(
        event(&countered(&cast(YOU, "null"))),
        Ok(TriggerEvent::Countered {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::Any,
        })
    );
    assert_eq!(
        event(&countered(&cast(OTHERS, "null"))),
        Ok(TriggerEvent::Countered {
            players: PlayerSet::Opponents(PlayerRef::You),
            spells: Filter::Any,
        })
    );
}

/// A `from` zone, an unset `by` and "this spell" refuse by shape.
#[test]
fn every_other_shape_refuses() {
    let from = r#"{"kind":"Hand","args":null}"#;
    for (ev, why) in [
        (countered(&cast(YOU, from)), "countered from"),
        (countered(&cast("null", "null")), "countered by"),
        (countered(r#"{"kind":"Source"}"#), "this spell countered"),
        (
            countered(r#"{"kind":"SameObject","args":{"kind":"Source"}}"#),
            "this spell countered",
        ),
        (
            countered(r#"{"kind":"CardType","args":"Creature"}"#),
            "countered objects",
        ),
    ] {
        let err = event(&ev).expect_err("refused");
        assert!(err.contains(why), "{err} does not name {why}");
    }
}
