//! The leaves-your-graveyard event's lowering (#4321; CR 603.10a, 603.2c, 404.1):
//! `Object { event: LeavesGraveyard }` lowers to `TriggerEvent::LeavesGraveyard`
//! with the graveyard's owner taken from its `InZone` member; any other place
//! for the owner refuses by name, never lowered as "any graveyard".

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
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
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OTHERS: &str = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;

fn zone(players: &str) -> String {
    format!(r#"{{"kind":"InZone","args":{{"Players":{{"players":{players},"zone":"Graveyard"}}}}}}"#)
}
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

fn leaves(objects: &str) -> String {
    format!(r#"{{"Object":{{"event":"LeavesGraveyard","objects":{objects}}}}}"#)
}

fn batch(inner: &str) -> String {
    format!(r#"{{"Batch":{{"count":null,"event":{inner},"including":null,"per":"Whole"}}}}"#)
}

fn all_of(a: &str, b: &str) -> String {
    format!(r#"{{"kind":"AllOf","args":[{a},{b}]}}"#)
}

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// CR 603.10a, 404.1: the `InZone` alone is "any card"; its owner is the row's.
#[test]
fn a_card_leaving_a_graveyard_lowers_with_its_owner() {
    assert_eq!(
        event(&leaves(&zone(YOU))),
        Ok(TriggerEvent::LeavesGraveyard {
            players: PlayerSet::One(PlayerRef::You),
            objects: Filter::Any,
        })
    );
    assert_eq!(
        event(&leaves(&zone(OTHERS))),
        Ok(TriggerEvent::LeavesGraveyard {
            players: PlayerSet::Opponents(PlayerRef::You),
            objects: Filter::Any,
        })
    );
}

/// "One or more creature cards": the other member of the `AllOf` is the card's
/// filter, and the batch wraps the event (CR 603.2c).
#[test]
fn a_batch_of_creature_cards_keeps_its_filter() {
    let inner = TriggerEvent::LeavesGraveyard {
        players: PlayerSet::One(PlayerRef::You),
        objects: Filter::Type(CardType::Creature),
    };
    assert_eq!(
        event(&batch(&leaves(&all_of(CREATURE, &zone(YOU))))),
        Ok(TriggerEvent::Batch(Box::new(inner.clone())))
    );
    assert_eq!(event(&leaves(&all_of(&zone(YOU), CREATURE))), Ok(inner));
}

/// An owner that is not one plain `InZone` member refuses by name.
#[test]
fn an_owner_anywhere_else_refuses() {
    let any_of = |a: &str, b: &str| format!(r#"{{"kind":"AnyOf","args":[{a},{b}]}}"#);
    let not = |a: &str| format!(r#"{{"kind":"Not","args":{a}}}"#);
    let want = Err("shape:leaves graveyard owner".to_owned());
    // No owner at all, two, one inside AnyOf, one inside Not.
    assert_eq!(event(&leaves(CREATURE)), want);
    assert_eq!(event(&leaves(&all_of(&zone(YOU), &zone(OTHERS)))), want);
    assert_eq!(event(&leaves(&any_of(&zone(YOU), CREATURE))), want);
    assert_eq!(event(&leaves(&all_of(CREATURE, &not(&zone(YOU))))), want);
    // Not a graveyard, or a shared scope.
    let hand = r#"{"kind":"InZone","args":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Hand"}}}"#;
    assert_eq!(event(&leaves(hand)), want);
    let shared = r#"{"kind":"InZone","args":{"Shared":"Graveyard"}}"#;
    assert_eq!(event(&leaves(shared)), want);
}
