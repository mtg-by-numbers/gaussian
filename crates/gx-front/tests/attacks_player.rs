//! "Whenever one or more creatures you control attack a player" (#4403; CR
//! 508.3b, 603.2c): `Batch { per: Defender, event: Attack { by: null,
//! defenders: Players(All | OpponentsOf(you)) } }` lowers to
//! `TriggerEvent::AttacksPlayer`, once for each player attacked, with the
//! count as `min`. A set `by` other than you, an `including`, a count other
//! than "at least" keep the refusal; planeswalkers are `AttacksEachDefender`.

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
    assert!(
        matches!(
            event(&any),
            Ok(TriggerEvent::AttacksEachDefender {
                players: PlayerSet::Opponents(_),
                walkers: false,
                ..
            })
        ),
        "any creature attacking an opponent"
    );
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

/// "You attack a player": the attackers are the controller's own, so the
/// filter gains the relation, and "one of your opponents" then lowers too.
#[test]
fn you_attack_a_player_counts_your_creatures() {
    let mine = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(gx_front::ir::filter::Relation::You),
    ]);
    let want = TriggerEvent::AttacksPlayer {
        attackers: mine,
        min: 1,
    };
    assert_eq!(
        event(&batch("null", YOU, ALL, "Defender", "null")),
        Ok(want.clone())
    );
    assert_eq!(
        event(&batch("null", YOU, OPPONENTS, "Defender", "null")),
        Ok(want)
    );
}

/// "An opponent attacks a player": the attackers are theirs (CR 508.3e).
#[test]
fn an_opponent_attacks_a_player_counts_their_creatures() {
    let theirs = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(gx_front::ir::filter::Relation::Opponent),
    ]);
    let by = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let want = TriggerEvent::AttacksPlayer {
        attackers: theirs,
        min: 1,
    };
    assert_eq!(event(&batch("null", by, ALL, "Defender", "null")), Ok(want));
}

/// Attackers of a player other than you or an opponent, an `including` and a count that is not "at
/// least" keep their refusals; one or more that attack any players are one event.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let exactly = r#"["Equal",{"kind":"Constant","args":2}]"#;
    for ev in [
        batch(
            "null",
            r#"{"kind":"One","args":{"kind":"Target","args":{}}}"#,
            ALL,
            "Defender",
            "null",
        ),
        batch("null", "null", ALL, "Defender", r#"{"kind":"Source"}"#),
        batch(exactly, "null", ALL, "Defender", "null"),
    ] {
        assert!(event(&ev).is_err(), "{ev} lowers");
    }
    let whole = event(&batch("null", "null", ALL, "Whole", "null"));
    assert!(
        matches!(&whole, Ok(TriggerEvent::Batch(e)) if matches!(**e, TriggerEvent::Attacks(_))),
        "{whole:?}"
    );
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
        assert!(
            !held(id),
            "{id} still refuses BatchPer::Defender: {:?}",
            v[id]
        );
        println!("{id}: {:?}", v[id]);
    }
    // "Attacking one of your opponents" is a filter now; the one that adds their
    // planeswalkers lowers too.
    let reasons = |id: &str| v[id].iter().any(|r| r.contains("shape:attacking defender"));
    assert!(!reasons("c8decfdf-1421-4649-acde-5215e7f08bb9"));
    assert!(!reasons("a0753b28-e693-4f5b-a4e4-846e933058d3"));
    // The one that names an opponent or a planeswalker they control lowers too.
    let walkers = "9cb741ae-14d6-4a8d-bfad-703abfe3682c";
    assert!(!held(walkers), "{walkers} still refuses: {:?}", v[walkers]);
}

/// Planeswalkers among the defenders group by the player who defends them:
/// every spelling of the defenders keeps its own flags.
#[test]
fn a_planeswalker_among_the_defenders_is_one_player() {
    let each = |opponents, walkers| TriggerEvent::AttacksEachDefender {
        attackers: Filter::Type(CardType::Creature),
        min: 1,
        players: if opponents {
            PlayerSet::Opponents(PlayerRef::You)
        } else {
            PlayerSet::All
        },
        walkers,
    };
    let opp_walkers =
        r#"{"PlayersAndPlaneswalkers":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    assert_eq!(
        event(&batch("null", "null", WALKERS, "Defender", "null")),
        Ok(each(false, true))
    );
    assert_eq!(
        event(&batch("null", "null", opp_walkers, "Defender", "null")),
        Ok(each(true, true))
    );
    // Any creature attacking "one of your opponents": not yours, so it is no `AttacksPlayer`.
    assert_eq!(
        event(&batch("null", "null", OPPONENTS, "Defender", "null")),
        Ok(each(true, false))
    );
}

/// "Attacks you with two or more creatures" counts the attackers of you; "one or more" keeps its own event.
#[test]
fn two_or_more_attackers_of_you_are_counted() {
    let you = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let by = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    assert!(matches!(
        event(&batch(TWO, by, you, "Defender", "null")),
        Ok(TriggerEvent::AttacksEachDefender {
            min: 2,
            players: PlayerSet::One(PlayerRef::You),
            walkers: false,
            ..
        })
    ));
    assert!(matches!(
        event(&batch("null", by, you, "Defender", "null")),
        Ok(TriggerEvent::Batch(_))
    ));
}
