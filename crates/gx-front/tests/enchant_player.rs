//! "Enchant player" and "enchant opponent" (`EnchantHosts::Players`, CR 702.5d,
//! 303.4a) lower to `Keyword::EnchantPlayer`, and "enchanted player" in the
//! player set of a step trigger (`PlayerRef::EnchantedBy`, CR 303.4, 701.3a)
//! to `PlayerRef::EnchantedBy(Source)`. The samples are written by hand in the
//! parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{ObjRef, PlayerRef, PlayerSet, Relation};
use gx_front::ir::keyword::Keyword;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, mech};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lower(v: &Value) -> Result<Ability, String> {
    mech::ability(v).unwrap_or_else(|| ability::ability(v))
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;

fn enchant(players: &str) -> Value {
    json(&format!(r#"{{"kind":"Enchant","args":{{"hosts":{{"Players":{players}}}}}}}"#))
}

/// Red on origin/main: `EnchantHosts::Players` refuses.
#[test]
fn enchant_player_lowers_to_any_player() {
    assert_eq!(
        lower(&enchant(r#"{"kind":"All"}"#)),
        Ok(Ability::Keyword(Keyword::EnchantPlayer(None)))
    );
}

#[test]
fn enchant_opponent_lowers_to_an_opponent() {
    let opp = format!(r#"{{"kind":"OpponentsOf","args":{YOU}}}"#);
    assert_eq!(
        lower(&enchant(&opp)),
        Ok(Ability::Keyword(Keyword::EnchantPlayer(Some(Relation::Opponent))))
    );
}

#[test]
fn enchant_any_other_player_set_refuses() {
    let you = format!(r#"{{"kind":"One","args":{YOU}}}"#);
    assert_eq!(lower(&enchant(&you)), Err("engine:enchant filter".to_owned()));
}

fn upkeep_trigger(players: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"args":{{"operation":{{"args":{{"amount":{{"args":2,"kind":"Constant"}},"players":{{"args":{{"kind":"EventSubject"}},"kind":"One"}}}},"kind":"Mill"}},"result":4294967295}},"kind":"Effect"}}]}},"event":{{"Turn":{{"players":{players},"point":"UpkeepBegins"}}}},
        "intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}"#
    ))
}

/// "At the beginning of enchanted player's upkeep" (CR 303.4, 603.2).
#[test]
fn a_step_trigger_of_the_enchanted_player_lowers() {
    let p = r#"{"kind":"One","args":{"kind":"EnchantedBy","args":{"kind":"Source"}}}"#;
    let lowered = lower(&upkeep_trigger(p));
    let Ok(Ability::Triggered { event, .. }) = lowered else {
        panic!("does not lower: {lowered:?}");
    };
    assert!(matches!(
        event,
        TriggerEvent::Step { players, .. }
            if players == PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source))
    ));
}

/// Only the source's own host is "enchanted player" here.
#[test]
fn the_player_another_object_enchants_refuses() {
    let p = r#"{"kind":"One","args":{"kind":"EnchantedBy","args":{"kind":"EventSubject"}}}"#;
    assert!(lower(&upkeep_trigger(p)).is_err());
}

/// "Creatures enchanted player controls" (CR 303.4, 701.3a, 109.5): a
/// controller filter naming the source's own host lowers to
/// `Relation::EnchantedPlayer`; another object's host stays refused.
#[test]
fn a_controller_filter_of_the_enchanted_player_lowers() {
    use gx_front::ir::filter::Filter;
    use gx_front::lower::filter::filter;
    let f = |src: &str| {
        filter(&json(&format!(
            r#"{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"EnchantedBy","args":{{"kind":"{src}"}}}}}}}}"#
        )))
    };
    assert_eq!(f("Source"), Ok(Filter::Controller(Relation::EnchantedPlayer)));
    assert!(f("EventSubject").is_err());
}
