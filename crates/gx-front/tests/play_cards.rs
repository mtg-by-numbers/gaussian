//! `Operation::PlayCards` lowering (CR 608.2g, 118.9): casting a card from a
//! zone set without paying its mana cost lowers to `Effect::PlayCards`, while
//! unsupported actions, actors, costs, exile flags and counts refuse by shape.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::play::PlayCards;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn spell(play_args: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 4}}, {{"Color": "Green"}}, {{"Color": "Green"}}]
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{
                        "modes": null,
                        "targets": []
                    }},
                    "body": {{
                        "instructions": [{{
                            "kind": "Optional",
                            "args": {{
                                "decider": {{"kind": "AbilityController"}},
                                "body": {{
                                    "instructions": [{{
                                        "kind": "Effect",
                                        "args": {{
                                            "operation": {{
                                                "kind": "PlayCards",
                                                "args": {play_args}
                                            }},
                                            "result": 4294967294
                                        }}
                                    }}]
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    )
}

const FREE_HAND_MV5: &str = r#"{
    "action": "CastSpell",
    "actor": {"kind": "One", "args": {"kind": "AbilityController"}},
    "cards": {
        "kind": "Zone",
        "args": {
            "filter": {
                "kind": "Property",
                "args": {
                    "property": "ManaValue",
                    "test": {
                        "kind": "Compare",
                        "args": {
                            "comparison": "LessOrEqual",
                            "value": {"kind": "Constant", "args": 5}
                        }
                    }
                }
            },
            "kind": "Card",
            "scope": {
                "Players": {
                    "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                    "zone": "Hand"
                }
            }
        }
    },
    "count": {"Exactly": {"kind": "Constant", "args": 1}},
    "group": null,
    "terms": {"cast_filter": null, "condition": null, "cost": "Free", "during": null, "effects": [], "face_down": null, "flash": false, "into_exile": false, "limit": null, "may_look": false, "spend_as": null, "then": null}
}"#;

fn face_rec(card_json: &str) -> FaceRec {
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
        card: json(card_json),
    }
}

#[test]
fn free_cast_from_hand_lowers() {
    let f = face_rec(&spell(FREE_HAND_MV5));
    let card = lower::lower(&f).expect("Operation::PlayCards lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell ability");
    };
    let expected_set = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Card,
            Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(5)),
        ]),
    };
    assert_eq!(
        body.effects,
        vec![Effect::May(vec![Effect::PlayCards(Box::new(PlayCards {
            copies: None,
            by: gx_ir::filter::PlayerRef::You,
            set: expected_set,
            free: true,
            instead: None,
            count: 1,
            into_exile: None,
            plays: false,
            any_mana_type: false,
            spell_filter: None,
        }))])]
    );
}

#[test]
fn non_cast_action_refuses() {
    for action in ["Either", "PlayLand"] {
        let body = FREE_HAND_MV5.replace("\"CastSpell\"", &format!("\"{action}\""));
        assert_eq!(
            lower::lower(&face_rec(&spell(&body))).err().as_deref(),
            Some("shape:play cards action")
        );
    }
}

/// CR 608.2g, 118.9: a cast the text gives no free cost is paid for; a cost that is neither refuses.
#[test]
fn a_normal_cost_is_paid_and_another_cost_refuses() {
    let paid = FREE_HAND_MV5.replace("\"Free\"", "\"Normal\"");
    let card = lower::lower(&face_rec(&spell(&paid))).expect("lowers");
    let s = format!("{:?}", card.abilities[0]);
    assert!(s.contains("PlayCards") && s.contains("free: false"), "{s}");
    let other = FREE_HAND_MV5.replace("\"Free\"", "\"Another\"");
    assert_eq!(
        lower::lower(&face_rec(&spell(&other))).err().as_deref(),
        Some("shape:play cards cost")
    );
}

/// CR 118.9: "by paying .. rather than paying its mana cost" is the cost of the cast.
#[test]
fn a_cost_rather_than_the_mana_cost_is_read() {
    for (part, read) in [
        ("LifeEqualToOwnManaValue", "Some(LifeOfManaValue)"),
        ("EnergyEqualToOwnManaValue", "Some(EnergyOfManaValue)"),
    ] {
        let cost = format!(r#"{{"Alternate":{{"kind":"Cost","args":{{"parts":["{part}"]}}}}}}"#);
        let body = FREE_HAND_MV5.replace("\"Free\"", &cost);
        let card = lower::lower(&face_rec(&spell(&body))).expect("lowers");
        let s = format!("{:?}", card.abilities[0]);
        assert!(s.contains("free: false") && s.contains(&format!("instead: {read}")), "{s}");
    }
}

/// A term beside the cost (the operation that was `PlayWith`) stays refused.
#[test]
fn another_term_refuses() {
    for (from, to) in [
        ("\"flash\": false", "\"flash\": true"),
        ("\"group\": null", "\"group\": 1"),
    ] {
        let body = FREE_HAND_MV5.replace(from, to);
        assert_ne!(body, FREE_HAND_MV5, "{from}");
        assert_eq!(
            lower::lower(&face_rec(&spell(&body))).err().as_deref(),
            Some("shape:play cards terms"),
            "{from}"
        );
    }
}

/// CR 608.2g, 404.1: a cast from a graveyard whose spell goes back to it is read as its zone.
#[test]
fn a_cast_from_a_graveyard_lowers() {
    let body = FREE_HAND_MV5.replace("\"zone\": \"Hand\"", "\"zone\": \"Graveyard\"");
    let card = lower::lower(&face_rec(&spell(&body))).expect("lowers");
    let s = format!("{:?}", card.abilities[0]);
    assert!(
        s.contains("zone: Graveyard") && s.contains("into_exile: None"),
        "{s}"
    );
}

/// "If that spell would be put into your graveyard, exile it instead" (CR 614.1a): a cast that says
/// so is read from a graveyard too.
#[test]
fn a_cast_from_a_graveyard_whose_spell_is_exiled_lowers() {
    let body = FREE_HAND_MV5
        .replace("\"into_exile\": false", "\"into_exile\": true")
        .replace("\"zone\": \"Hand\"", "\"zone\": \"Graveyard\"");
    let card = lower::lower(&face_rec(&spell(&body))).expect("lowers");
    let s = format!("{:?}", card.abilities[0]);
    assert!(
        s.contains("zone: Graveyard") && s.contains("into_exile: Some(Any)"),
        "{s}"
    );
}

#[test]
fn non_controller_actor_refuses() {
    let body = FREE_HAND_MV5.replace(
        r#""actor": {"kind": "One", "args": {"kind": "AbilityController"}}"#,
        r#""actor": {"kind": "All"}"#,
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&body))).err().as_deref(),
        Some("shape:play cards actor")
    );
}

#[test]
fn non_one_count_refuses() {
    let body = FREE_HAND_MV5.replace(
        r#""count": {"Exactly": {"kind": "Constant", "args": 1}}"#,
        r#""count": {"Exactly": {"kind": "Constant", "args": 2}}"#,
    );
    assert_eq!(
        lower::lower(&face_rec(&spell(&body))).err().as_deref(),
        Some("shape:play cards count")
    );
}

/// "If an instant spell cast this way would be put into your graveyard, exile it instead", the instruction after
/// the cast, is a term of it (CR 614.1a); one about another result stays an effect no reader takes.
#[test]
fn an_exile_of_some_of_the_spells_cast_joins_the_cast() {
    let exile = |result: u8| {
        format!(
            r#"{{"kind": "Effect", "args": {{"result": 4294967294, "operation": {{"kind": "CreateReplacement", "args": {{
                "body": {{"instructions": [{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{
                    "kind": "ModifyEvent", "args": {{"change": {{"SetDestination": "Exile"}}}}}}}}}}]}},
                "duration": "Indefinite", "limit": "UntilExpired",
                "event": {{"ZoneChange": {{"from": "Stack", "to": "Graveyard", "objects": {{"kind": "AllOf", "args": [
                    {{"kind": "CardType", "args": "Instant"}},
                    {{"kind": "InSet", "args": {{"kind": "Transition", "args": {{"phase": "After", "result": {result}}}}}}}
                ]}}}}}}}}}}}}}}"#
        )
    };
    let two = |result| {
        let one = spell(FREE_HAND_MV5).replace("\"result\": 4294967294", "\"result\": 0");
        let (at, _) = one.rmatch_indices(']').nth(2).expect("the steps");
        format!("{},{}{}", &one[..at], exile(result), &one[at..])
    };
    let card = lower::lower(&face_rec(&two(0))).expect("lowers");
    let s = format!("{:?}", card.abilities[0]);
    assert!(s.contains("into_exile: Some(AllOf([Type(Instant)]))"), "{s}");
    assert!(lower::lower(&face_rec(&two(7))).is_err());
}
