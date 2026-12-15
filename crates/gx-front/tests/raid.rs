//! "Whenever you attack" lowered (M1P-5b, the trigger half; CR 508.3d): the
//! release's `Player { event: Attacks, objects: null, players }` trigger event
//! lowers to `TriggerEvent::AttacksWith` with any attacker and a minimum of
//! one; objects set refuse by shape. Raid, the condition half (CR 508.1,
//! 603.4): "if you attacked this turn", an `EventHistory` of the controller's
//! attacks this turn, lowers to `Expr::TurnHistory` of `History::Attacked`
//! compared with 1; another player, measure or window refuses by shape. The
//! kind `PlayerEvent::Attacks` is exempted in an ability whose every use of it
//! is one of the two.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::arith::{Expr, History};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value};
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
        meld: None,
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

/// The kind is exempted in the trigger and in the attack history; any other
/// use (here a bare event spec outside both) keeps the kind's refusal.
#[test]
fn the_trigger_event_and_the_history_are_exempted() {
    let trig = json::parse(triggered(&attacks("null", YOU)).as_bytes()).expect("json");
    assert!(lower::lanes::exempt(&trig, KIND));
    assert!(!lower::lanes::exempt(&trig, "PlayerEvent::Draws"));
    let history = json::parse(history(YOU, "ThisTurn").as_bytes()).expect("json");
    assert!(lower::lanes::exempt(&history, KIND));
    let bare = json::parse(attacks("null", YOU).as_bytes()).expect("json");
    assert!(!lower::lanes::exempt(&bare, KIND));
}

/// CR 508.3d, 603.2, 603.7: the player's attack under a condition on the event
/// ("whenever you attack while ...") or in a delayed trigger an ability creates
/// ("whenever you attack this turn") is a use of the event as a trigger's own;
/// an attack event with no trigger around it is not.
#[test]
fn a_conditioned_or_created_attack_trigger_is_exempted() {
    let ev = attacks("null", YOU);
    let filtered = format!(
        r#"{{"Filtered":{{"condition":{{"kind":"Compare","args":{{}}}},"event":{ev}}}}}"#
    );
    let trig = json::parse(triggered(&filtered).as_bytes()).expect("json");
    assert!(lower::lanes::exempt(&trig, KIND));
    let created = format!(
        r#"{{"kind":"CreateTrigger","args":{{"event":{ev},"duration":"EndOfTurn","once":false}}}}"#
    );
    let created = json::parse(created.as_bytes()).expect("json");
    assert!(lower::lanes::exempt(&created, KIND));
    let outside = format!(r#"{{"kind":"Other","args":{{"event":{filtered}}}}}"#);
    let outside = json::parse(outside.as_bytes()).expect("json");
    assert!(!lower::lanes::exempt(&outside, KIND));
}

/// The controller's attacks counted over `window`.
fn history(players: &str, window: &str) -> String {
    format!(
        r#"{{"kind":"EventHistory","args":{{"event":{},"measure":"Occurrences","window":"{window}"}}}}"#,
        attacks("null", players)
    )
}

/// An end-step trigger that draws a card if `history` is at least one.
fn raid(history: &str) -> String {
    let ev = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"point":"EndStepBegins"}}"#;
    let cond = format!(
        r#"{{"kind":"Compare","args":{{"left":{history},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":1}}}}}}}}}}"#
    );
    triggered(ev).replace(
        r#""intervening_if":null"#,
        &format!(r#""intervening_if":{cond}"#),
    )
}

/// The intervening "if" of the lowered trigger, or the refusal.
fn intervening(ability: &str) -> Result<Cond, String> {
    let c = lower::lower(&card(ability))?;
    match &c.abilities[..] {
        [Ability::Triggered { body, .. }] => match body.effects.first() {
            Some(Effect::Intervening(k)) => Ok(k.clone()),
            other => panic!("an intervening if expected, got {other:?}"),
        },
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// CR 508.1, 603.4: "if you attacked this turn" is the controller's attack
/// history this turn, at least one.
#[test]
fn raid_lowers_to_the_controllers_attack_history() {
    let want = Cond::Compare(
        Value::Expr(Box::new(Expr::TurnHistory(
            PlayerSet::One(PlayerRef::You),
            History::Attacked,
        ))),
        Cmp::Ge,
        Value::Fixed(1),
    );
    assert_eq!(intervening(&raid(&history(YOU, "ThisTurn"))), Ok(want));
}

/// Another player's attacks, or another window, are not this shape.
#[test]
fn another_player_or_window_refuses_by_shape() {
    let theirs = r#"{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventSubject"}}}"#;
    assert_eq!(
        intervening(&raid(&history(theirs, "ThisTurn"))),
        Err("shape:attack history players".into())
    );
    assert_eq!(
        intervening(&raid(&history(YOU, "ThisCombat"))),
        Err("shape:attack history window".into())
    );
}
