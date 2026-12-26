//! "Whenever enchanted player is attacked" (CR 508.3b, 303.4, 701.3a, 603.2c):
//! `Batch { per: Defender, event: Attack { defenders: Players(One(EnchantedBy(
//! Source))) } }` lowers to `TriggerEvent::AttacksEnchantedPlayer`, and "that
//! player" and "each opponent attacking that player" of its body read the
//! enchanted player (`PlayerRef::EnchantedBy`, `Cond::AttacksEnchanted`). An event
//! that names who attacks (`by`) has the attacker as its player (CR 508.3e). The
//! samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_front::ir::flow::Cond;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const ENCHANTED: &str = r#"{"Players":{"kind":"One","args":{"kind":"EnchantedBy","args":{"kind":"Source"}}}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const THAT: &str = r#"{"kind":"One","args":{"kind":"EventSubject"}}"#;
/// "Each opponent attacking that player": the opponents with the matching attack.
const ATTACKING: &str = r#"{"kind":"Intersection","args":[{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},{"kind":"Matching","args":{"binding":0,"condition":{"kind":"PlayerAttacks","args":{"attacker":{"kind":"Bound","args":0},"defender":{"kind":"EventSubject"}}}}}]}"#;

fn draw(players: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{players}}}}}}}}}"#
    )
}

fn card(event: &str, body: &str) -> FaceRec {
    let text = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":["Aura","Curse"],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{body}]}}}}}}]}}"#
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
        card: json::parse(text.as_bytes()).expect("card json"),
    }
}

fn batch(attackers: &str, by: &str, defenders: &str) -> String {
    format!(
        r#"{{"Batch":{{"count":null,"event":{{"Attack":{{"attackers":{attackers},"by":{by},"defenders":{defenders}}}}},"including":null,"per":"Defender"}}}}"#
    )
}

fn lowered(event: &str, body: &str) -> Result<(TriggerEvent, Vec<Effect>), String> {
    let c = lower::lower(&card(event, body))?;
    match c.abilities.into_iter().next() {
        Some(Ability::Triggered { event, body, .. }) => Ok((event, body.effects)),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

const ALL: &str = r#"{"kind":"All"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// Red on main: `BatchPer::Defender` refuses the enchanted player.
#[test]
fn an_attack_on_the_enchanted_player_lowers() {
    let want = TriggerEvent::AttacksEnchantedPlayer {
        attackers: Filter::Type(CardType::Creature),
        min: 1,
    };
    let ev = batch(CREATURE, ALL, ENCHANTED);
    assert_eq!(lowered(&ev, &draw(THAT)).map(|x| x.0), Ok(want));
}

/// "Whenever a player attacks enchanted player, that attacking player" (CR 508.3e):
/// the event names who attacks, so its player is the attacker, the active player.
#[test]
fn that_player_of_an_attack_by_a_player_is_the_attacker() {
    let ev = batch(CREATURE, ALL, ENCHANTED);
    let (_, body) = lowered(&ev, &draw(THAT)).expect("lowers");
    let want = PlayerSet::One(PlayerRef::ActivePlayer);
    assert!(matches!(&body[..], [Effect::Draw(p, _)] if *p == want), "{body:?}");
}

/// "Whenever enchanted player is attacked, that player" (CR 508.3b): the event names
/// no attacker, so "that player" of the body is the enchanted player.
#[test]
fn that_player_of_the_body_is_the_enchanted_player() {
    let ev = batch(CREATURE, "null", ENCHANTED);
    let (_, body) = lowered(&ev, &draw(THAT)).expect("lowers");
    let want = PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source));
    assert!(matches!(&body[..], [Effect::Draw(p, _)] if *p == want), "{body:?}");
}

/// "Permanents that player controls" (CR 508.3b, 508.3e): a filter has no word for that seat yet, and
/// the event's own seat is another one, so it is refused.
#[test]
fn what_that_player_controls_is_refused_in_a_filter() {
    let count = format!(
        r#"{{"kind":"Draw","args":{{"amount":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"ControlledBy","args":{THAT}}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}},"players":{ALL}}}}}"#
    );
    let body = format!(r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{count}}}}}"#);
    for by in [ALL, "null"] {
        let got = lowered(&batch(CREATURE, by, ENCHANTED), &body);
        assert_eq!(got.expect_err("refused"), "shape:relation");
    }
}

/// "Each opponent attacking that player": the opponents loop, its body done at
/// the seats whose creatures attack the enchanted player (CR 508.1b, 608.2c).
#[test]
fn each_opponent_attacking_that_player_is_a_loop_with_the_attack_test() {
    let ev = batch(ANY, "null", ENCHANTED);
    let (_, body) = lowered(&ev, &draw(ATTACKING)).expect("lowers");
    let [Effect::ForEachPlayer(each)] = &body[..] else {
        panic!("one loop expected: {body:?}");
    };
    let [Effect::If { cond, .. }] = &each.body[..] else {
        panic!("one test expected: {:?}", each.body);
    };
    assert_eq!(*cond, Cond::AttacksEnchanted(PlayerRef::Bound(each.binding)));
}

fn single(attackers: &str, by: &str, defenders: &str) -> String {
    format!(r#"{{"Attack":{{"attackers":{attackers},"by":{by},"defenders":{defenders}}}}}"#)
}

/// "Whenever a creature attacks enchanted player" (CR 508.3a, 303.4, 701.3a): one
/// trigger for each attacker; "it" and "its controller" read that creature.
/// Red on main: `shape:attack defenders`.
#[test]
fn a_creature_attacking_the_enchanted_player_lowers_per_attacker() {
    let ev = single(CREATURE, ALL, ENCHANTED);
    let want = TriggerEvent::AttacksEnchanted { attackers: Filter::Type(CardType::Creature) };
    assert_eq!(lowered(&ev, &draw(THAT)).map(|x| x.0), Ok(want));
}

/// The attacker's controller is no test: a creature of any player counts.
#[test]
fn a_set_attacking_player_is_another_event() {
    let ev = single(CREATURE, r#"{"kind":"One","args":{"kind":"AbilityController"}}"#, ENCHANTED);
    assert!(lowered(&ev, &draw(THAT)).is_err());
}
