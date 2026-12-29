//! Gift lowering (CR 702.174a, 702.174b, 702.174j, 702.174m): a one-shot's
//! promised and unpromised branches become one spell with the gift first and
//! a promised-only target; a permanent's gift becomes an enters trigger with
//! the leading intervening "if the gift was promised", beside the card's own
//! gift-promised trigger.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, PlayerDeed, TriggerEvent};
use gx_ir::effect::{Effect, KeywordAct, TargetBase, TargetKind};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

fn instant_json() -> String {
    r#"{
        "characteristics": {
            "card_types": ["Instant"],
            "supertypes": [],
            "subtypes": [],
            "mana_cost": [{"Generic": 0}],
            "power_toughness": null
        },
        "abilities": [
            {"kind": "WithPresentation", "args": {"label": null, "reminder": true, "ability":
                {"kind": "Gift", "args": {
                    "gift": [{"instructions": [
                        {"kind": "Effect", "args": {"result": 1, "operation": {"kind": "Draw", "args": {
                            "amount": {"kind": "Constant", "args": 1},
                            "players": {"kind": "One", "args": {"kind": "GiftedPlayer"}}}}}}
                    ]}],
                    "promised": {"kind": "Spell", "args": {
                        "announcement": {"modes": null, "targets": [
                            {"chooser": null, "constraints": [], "distribute": null,
                             "count": {"Exactly": {"kind": "Constant", "args": 1}},
                             "filter": {"kind": "Any"}, "kind": "Player",
                             "players": {"kind": "All"}, "slot": 0},
                            {"chooser": null, "constraints": [], "distribute": null,
                             "count": {"Exactly": {"kind": "Constant", "args": 1}},
                             "filter": {"args": "Creature", "kind": "CardType"},
                             "kind": {"Object": {"kind": "Permanent", "zones": ["Battlefield"]}},
                             "players": null, "slot": 1}
                        ]},
                        "body": {"instructions": [
                            {"kind": "Effect", "args": {"result": 2, "operation": {"kind": "Draw", "args": {
                                "amount": {"kind": "Constant", "args": 3},
                                "players": {"kind": "One", "args": {"kind": "Target", "args": {"slot": 0, "index": 0}}}}}}},
                            {"kind": "Effect", "args": {"result": 3, "operation": {"kind": "SetTapped", "args": {
                                "objects": {"kind": "One", "args": {"kind": "Target", "args": {"slot": 1, "index": 0}}},
                                "tapped": true}}}}
                        ]}
                    }},
                    "unpromised": {"kind": "Spell", "args": {
                        "announcement": {"modes": null, "targets": [
                            {"chooser": null, "constraints": [], "distribute": null,
                             "count": {"Exactly": {"kind": "Constant", "args": 1}},
                             "filter": {"kind": "Any"}, "kind": "Player",
                             "players": {"kind": "All"}, "slot": 0}
                        ]},
                        "body": {"instructions": [
                            {"kind": "Effect", "args": {"result": 4, "operation": {"kind": "Draw", "args": {
                                "amount": {"kind": "Constant", "args": 1},
                                "players": {"kind": "One", "args": {"kind": "Target", "args": {"slot": 0, "index": 0}}}}}}}
                        ]}
                    }}
                }}
            }}
        ]
    }"#
    .to_owned()
}

fn creature_json() -> String {
    r#"{
        "characteristics": {
            "card_types": ["Creature"],
            "supertypes": [],
            "subtypes": [],
            "mana_cost": [{"Generic": 0}],
            "power_toughness": [4, 4]
        },
        "abilities": [
            {"kind": "WithPresentation", "args": {"label": null, "reminder": true, "ability":
                {"kind": "Gift", "args": {
                    "gift": [{"instructions": [
                        {"kind": "Effect", "args": {"result": 1, "operation": {"kind": "Draw", "args": {
                            "amount": {"kind": "Constant", "args": 1},
                            "players": {"kind": "One", "args": {"kind": "GiftedPlayer"}}}}}}
                    ]}],
                    "promised": null,
                    "unpromised": null
                }}
            }},
            {"kind": "Triggered", "args": {
                "event": {"ZoneChange": {"from": null, "to": "Battlefield",
                    "objects": {"kind": "SameObject", "args": {"kind": "Source"}}}},
                "intervening_if": {"kind": "GiftPromised", "args": true},
                "limits": {"per_turn": null, "total": null},
                "announcement": {"modes": null, "targets": []},
                "body": {"instructions": [
                    {"kind": "Effect", "args": {"result": 2, "operation": {"kind": "GainLife", "args": {
                        "amount": {"kind": "Constant", "args": 2},
                        "players": {"kind": "One", "args": {"kind": "AbilityController"}}}}}}
                ]}
            }}
        ]
    }"#
    .to_owned()
}

/// The record that their player gave the gift, after its instructions (CR 702.174c).
fn gift_given() -> Effect {
    Effect::KeywordAct(Box::new(KeywordAct::Did(
        PlayerRef::You,
        PlayerDeed::GivesGift,
    )))
}

fn gift_draw() -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::GiftedPlayer), Value::Fixed(1))
}

#[test]
fn an_instant_lowers_the_gift_first_and_marks_the_promised_target() {
    let card = lower::lower(&face_rec(&instant_json())).expect("the gift instant lowers");

    assert!(
        card.abilities.contains(&Ability::Keyword(Keyword::Gift)),
        "the gift keyword lowers: {:?}",
        card.abilities
    );
    let Some(Ability::Spell(b)) = card
        .abilities
        .iter()
        .find(|a| matches!(a, Ability::Spell(_)))
    else {
        panic!("no spell: {:?}", card.abilities);
    };
    assert_eq!(b.targets.len(), 2, "{:?}", b.targets);
    assert_eq!(b.targets[0].kind, TargetKind::Player);
    assert_eq!(
        b.targets[1].kind,
        TargetKind::GiftOnly(TargetBase::Object(Zone::Battlefield))
    );
    assert_eq!(b.effects.len(), 2, "{:?}", b.effects);
    let Effect::If {
        cond,
        then,
        otherwise,
    } = &b.effects[0]
    else {
        panic!("first effect is not an If: {:?}", b.effects);
    };
    assert_eq!(cond, &Cond::GiftPromised);
    assert_eq!(then, &vec![gift_draw(), gift_given()]);
    assert!(otherwise.is_empty());
    let Effect::If { cond, .. } = &b.effects[1] else {
        panic!("second effect is not an If: {:?}", b.effects);
    };
    assert_eq!(cond, &Cond::GiftPromised);
}

#[test]
fn a_permanent_lowers_the_gift_to_an_enters_trigger_beside_its_own() {
    let card = lower::lower(&face_rec(&creature_json())).expect("the gift creature lowers");
    assert!(
        card.abilities.contains(&Ability::Keyword(Keyword::Gift)),
        "the gift keyword lowers: {:?}",
        card.abilities
    );
    let triggers: Vec<_> = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, body } => Some((event, body)),
            _ => None,
        })
        .collect();
    assert_eq!(triggers.len(), 2, "{:?}", card.abilities);
    let enters = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: gx_ir::filter::Filter::SameObject(ObjRef::Source),
    };
    assert!(triggers.iter().all(|(e, _)| **e == enters));
    let (gift, own) = if triggers[0].1.effects.contains(&gift_draw()) {
        (triggers[0], triggers[1])
    } else {
        (triggers[1], triggers[0])
    };
    assert_eq!(
        gift.1.effects.first(),
        Some(&Effect::Intervening(Cond::GiftPromised))
    );
    assert_eq!(gift.1.effects[1..], [gift_draw(), gift_given()]);
    assert_eq!(
        own.1.effects.first(),
        Some(&Effect::Intervening(Cond::GiftPromised))
    );
}
