//! "Whenever one or more creatures an opponent controls attack you and aren't
//! blocked" (#5152; CR 508.1b, 509.1h, 603.2c): the release's `AttackUnblocked`
//! event lowers to a batch of `AttacksUnblocked` for attackers attacking the
//! controller, and "that player" of its body is the attackers' controller.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::filter::{CardType, Filter, PlayerRef, Relation};

/// An enchantment whose one trigger waits for `event` and draws a card for "that player".
fn card(event: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"EventSubject"}}}}}}}}}}}}]}}}}}}]}}"#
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

fn spec(count: &str, defenders: &str) -> String {
    format!(
        r#"{{"AttackUnblocked":{{"attackers":{{"kind":"CardType","args":"Creature"}},"count":{count},"defenders":{defenders}}}}}"#
    )
}

const ONE: &str = r#"["GreaterOrEqual",{"kind":"Constant","args":1}]"#;
const TWO: &str = r#"["GreaterOrEqual",{"kind":"Constant","args":2}]"#;
const YOU: &str = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

fn lowered(ev: &str) -> Result<(TriggerEvent, String), String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, body }] => Ok((event.clone(), format!("{:?}", body.effects))),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// CR 508.1b, 509.1h: attackers of you that nothing blocks, one trigger for the batch;
/// "that player" is the attackers' controller, the active player (CR 508.1).
#[test]
fn one_or_more_attack_you_and_are_not_blocked_lowers_to_a_batch() {
    let (event, body) = lowered(&spec(ONE, YOU)).expect("lowers");
    assert_eq!(
        event,
        TriggerEvent::Batch(Box::new(TriggerEvent::AttacksUnblocked(Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::AttackingPlayer(Relation::You),
        ]))))
    );
    assert!(body.contains(&format!("{:?}", PlayerRef::ActivePlayer)), "{body}");
}

/// A count above one, and a defender set other than the controller, keep the refusal.
#[test]
fn another_count_or_defender_refuses() {
    assert_eq!(lowered(&spec(TWO, YOU)), Err("shape:attack unblocked count".into()));
    let walkers = r#"{"PlayersAndPlaneswalkers":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    assert_eq!(lowered(&spec(ONE, walkers)), Err("shape:attack unblocked defenders".into()));
    let all = r#"{"Players":{"kind":"All"}}"#;
    assert_eq!(lowered(&spec(ONE, all)), Err("shape:attack unblocked defenders".into()));
}
