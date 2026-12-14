//! "Whenever one or more creatures you control attack a player" (#4403; CR
//! 508.3b, 603.2c): `Batch { per: Defender, event: Attack { by: null,
//! defenders: Players(All | OpponentsOf(you)) } }` lowers to
//! `TriggerEvent::AttacksPlayer`, once for each player attacked, with the
//! count as `min`. A set `by`, an `including`, planeswalkers among the
//! defenders or a count other than "at least" keep the refusal.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::filter::{CardType, Filter};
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

fn batch(count: &str, by: &str, defenders: &str, per: &str, including: &str) -> String {
    format!(
        r#"{{"Batch":{{"count":{count},"event":{{"Attack":{{"attackers":{{"kind":"CardType","args":"Creature"}},"by":{by},"defenders":{defenders}}}}},"including":{including},"per":"{per}"}}}}"#
    )
}

const ALL: &str = r#"{"Players":{"kind":"All"}}"#;
const OPPONENTS: &str = r#"{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
const WALKERS: &str = r#"{"PlayersAndPlaneswalkers":{"kind":"All"}}"#;
const TWO: &str = r#"["GreaterOrEqual",{"kind":"Constant","args":2}]"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn per_player(min: u8) -> TriggerEvent {
    TriggerEvent::AttacksPlayer {
        attackers: Filter::Type(CardType::Creature),
        min,
    }
}

/// "One or more" is a count of one, on all players or on opponents.
#[test]
fn one_or_more_attack_a_player_lowers_per_player() {
    assert_eq!(
        event(&batch("null", "null", ALL, "Defender", "null")),
        Ok(per_player(1))
    );
}

/// "One of your opponents" is the same event when the attackers are yours. With
/// any creature as attacker it is not: another player may attack you.
#[test]
fn opponents_need_attackers_of_yours() {
    let any = batch("null", "null", OPPONENTS, "Defender", "null");
    assert!(event(&any).is_err(), "any creature attacking an opponent");
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let mine = format!(
        r#"{{"kind":"AllOf","args":[{creature},{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}}"#
    );
    let got = event(&any.replacen(creature, &mine, 1));
    assert!(
        matches!(got, Ok(TriggerEvent::AttacksPlayer { min: 1, .. })),
        "{got:?}"
    );
}

/// "Two or more" is the least number of attackers of one player.
#[test]
fn a_count_is_the_least_number_of_attackers() {
    assert_eq!(
        event(&batch(TWO, "null", ALL, "Defender", "null")),
        Ok(per_player(2))
    );
}

/// A planeswalker among the defenders, a set `by`, an `including` and a count
/// that is not "at least" keep their refusals.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let exactly = r#"["Equal",{"kind":"Constant","args":2}]"#;
    for ev in [
        batch("null", "null", WALKERS, "Defender", "null"),
        batch("null", YOU, ALL, "Defender", "null"),
        batch("null", "null", ALL, "Defender", r#"{"kind":"Source"}"#),
        batch(exactly, "null", ALL, "Defender", "null"),
        batch("null", "null", ALL, "Whole", "null"),
    ] {
        assert!(event(&ev).is_err(), "{ev} lowers");
    }
}

/// Real cards of the pool (Oracle ids): the seven that read the new batch
/// lower or stop on something else, the one that also names planeswalkers
/// keeps `BatchPer::Defender`, and the commander of list 091 loses it only.
#[test]
fn real_cards_lose_the_defender_refusal_or_keep_it() {
    use gx_front::lower::verdicts;
    use gx_front::ogram::{self, Release};
    let Some(dir) = ogram::default_dir() else {
        println!("attacks_player: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let v = verdicts(&rel).expect("verdicts");
    let held = |id: &str| v[id].iter().any(|r| r.contains("BatchPer::Defender"));
    for id in [
        "e3b70a85-4296-411f-a673-7992b0c8a9aa",
        "467c9fe6-d1d3-4242-bc0c-e522b4f21d56",
        "9b836c32-84f0-41ae-b7d9-67b92c743c60",
        "adfd6c2d-a7f8-4f5c-bc31-d65c8150ed49",
        "fec6a4a7-4ded-4062-b99b-c1826dea7113",
        "2962cfc6-6557-4aee-a95a-8ca3bb06eb29",
        "72eabfcc-61b6-4a07-9a9c-b40a9c05cf66",
        "4012b400-7dcd-43d6-8806-39a3cb743d8f",
    ] {
        assert!(!held(id), "{id} still refuses BatchPer::Defender: {:?}", v[id]);
        println!("{id}: {:?}", v[id]);
    }
    let walkers = "9cb741ae-14d6-4a8d-bfad-703abfe3682c";
    assert!(held(walkers), "{walkers} must keep its refusal: {:?}", v[walkers]);
}
