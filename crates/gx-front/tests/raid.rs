//! "Whenever you attack" lowered (M1P-5b, the trigger half; CR 508.3d): the
//! release's `Player { event: Attacks, objects: null, players }` trigger event
//! lowers to `TriggerEvent::AttacksWith` with any attacker and a minimum of
//! one; objects set refuse by shape. The kind `PlayerEvent::Attacks` is
//! exempted only in an ability whose every use of it is a trigger event: the
//! raid condition ("if you attacked this turn", an `EventHistory` of the same
//! event) keeps the kind's refusal.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const KIND: &str = "PlayerEvent::Attacks";
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

/// The player's attack event spec.
fn attacks(objects: &str, players: &str) -> String {
    format!(r#"{{"Player":{{"event":"Attacks","objects":{objects},"players":{players}}}}}"#)
}

/// A triggered ability waiting for `event` that draws a card.
fn triggered(event: &str) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"event":{event},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}"#
    )
}

/// An enchantment with the one ability `ability`.
fn card(ability: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{ability}]}}"#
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

/// The lowered trigger event, or the refusal.
fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(&triggered(ev)))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// The declaration of one or more attackers by `players` (CR 508.3d).
fn declaration(players: PlayerSet) -> TriggerEvent {
    TriggerEvent::AttacksWith {
        players,
        attackers: Filter::Any,
        min: 1,
    }
}

/// CR 508.3d: "whenever you attack" and "whenever an opponent attacks" are
/// one declaration of attackers by that player, any creature counted.
#[test]
fn a_players_attack_lowers_to_one_declaration() {
    assert_eq!(
        event(&attacks("null", YOU)),
        Ok(declaration(PlayerSet::One(PlayerRef::You)))
    );
    assert_eq!(
        event(&attacks("null", OPPONENTS)),
        Ok(declaration(PlayerSet::Opponents(PlayerRef::You)))
    );
}

/// An attack with named objects is not this shape: refused, never lowered as
/// any attacker.
#[test]
fn an_attack_with_objects_refuses_by_shape() {
    let objects = r#"{"kind":"CardType","args":"Creature"}"#;
    assert_eq!(
        event(&attacks(objects, YOU)),
        Err("shape:player attacks objects".into())
    );
}

/// The kind is exempted in the trigger, and only there: a raid condition
/// reads the same event in an `EventHistory` and keeps the kind's refusal.
#[test]
fn only_the_trigger_event_is_exempted() {
    let trig = json::parse(triggered(&attacks("null", YOU)).as_bytes()).expect("json");
    assert!(lower::lanes::exempt(&trig, KIND));
    assert!(!lower::lanes::exempt(&trig, "PlayerEvent::Draws"));
    let raid = format!(
        r#"{{"kind":"EventHistory","args":{{"event":{},"measure":"Occurrences","window":"ThisTurn"}}}}"#,
        attacks("null", YOU)
    );
    let history = json::parse(raid.as_bytes()).expect("json");
    assert!(!lower::lanes::exempt(&history, KIND));
    let both = format!(r#"[{},{raid}]"#, triggered(&attacks("null", YOU)));
    let both = json::parse(both.as_bytes()).expect("json");
    assert!(!lower::lanes::exempt(&both, KIND));
}
