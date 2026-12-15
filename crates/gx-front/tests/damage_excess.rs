//! A `DealDamage` whose rider sends excess damage to the damaged
//! creature's controller lowers to `Effect::DamageExcess` (CR 120.2, 120.4a);
//! one with no rider keeps `Effect::DamageFrom`, and a rider naming any
//! other object is refused.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, Prop};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The card JSON of a two-target sorcery whose one instruction is `kind`
/// with the given `source`, `recipients`, `amount` and `rider`.
fn spell(kind: &str, source: &str, recipients: &str, amount: &str, rider: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 4}}]
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{
                        "modes": null,
                        "targets": [
                            {{
                                "slot": 0,
                                "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
                                "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
                                "filter": {{"kind": "CardType", "args": "Creature"}},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            }},
                            {{
                                "slot": 1,
                                "count": {{"Exactly": {{"kind": "Constant", "args": 1}}}},
                                "kind": "DamageRecipient",
                                "filter": {{"kind": "Any"}},
                                "chooser": null,
                                "constraints": [],
                                "distribute": null,
                                "players": null
                            }}
                        ]
                    }},
                    "body": {{
                        "instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "operation": {{
                                    "kind": "{kind}",
                                    "args": {{
                                        "source": {source},
                                        "recipients": {recipients},
                                        "amount": {amount},
                                        "preventable": true,
                                        "rider": {rider},
                                        "additional": []
                                    }}
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    )
}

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

fn effects(card: &str) -> Vec<Effect> {
    let card = lower::lower(&face_rec(card)).expect("the spell lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell");
    };
    body.effects.clone()
}

const TARGET_0: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
const TO_TARGET_1: &str = r#"{"kind":"Objects","args":{"kind":"One","args":{"kind":"Target","args":{"slot":1,"index":0}}}}"#;
const POWER_OF_TARGET_0: &str = r#"{"kind":"ObjectProperty","args":{"property":"Power","object":{"kind":"Target","args":{"slot":0,"index":0}},"information":"CurrentOrLastKnown"}}"#;
const CONTROLLER_OF_TARGET_1: &str =
    r#"{"ExcessTo":{"kind":"ControllerOf","args":{"kind":"Target","args":{"slot":1,"index":0}}}}"#;
const CONTROLLER_OF_TARGET_0: &str =
    r#"{"ExcessTo":{"kind":"ControllerOf","args":{"kind":"Target","args":{"slot":0,"index":0}}}}"#;

#[test]
fn a_rider_lowers_to_damage_excess() {
    let card = spell(
        "DealDamage",
        TARGET_0,
        TO_TARGET_1,
        POWER_OF_TARGET_0,
        CONTROLLER_OF_TARGET_1,
    );
    assert_eq!(
        effects(&card),
        vec![Effect::DamageExcess {
            source: ObjRef::Target(0),
            to: ObjRef::Target(1),
            amount: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }]
    );
}

/// The source's own damage (CR 120.2) keeps its rider too: the plain
/// operation's union path never takes a rider.
#[test]
fn a_rider_on_the_source_s_own_damage_lowers_to_damage_excess() {
    let card = spell(
        "DealDamage",
        r#"{"kind":"Source"}"#,
        TO_TARGET_1,
        r#"{"kind":"Constant","args":3}"#,
        CONTROLLER_OF_TARGET_1,
    );
    assert_eq!(
        effects(&card),
        vec![Effect::DamageExcess {
            source: ObjRef::Source,
            to: ObjRef::Target(1),
            amount: Num::Fixed(3),
        }]
    );
}

#[test]
fn a_plain_deal_damage_keeps_damage_from() {
    let card = spell(
        "DealDamage",
        TARGET_0,
        TO_TARGET_1,
        POWER_OF_TARGET_0,
        "null",
    );
    assert_eq!(
        effects(&card),
        vec![Effect::DamageFrom {
            source: ObjRef::Target(0),
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }]
    );
}

#[test]
fn a_rider_on_some_other_object_is_refused() {
    let card = spell(
        "DealDamage",
        TARGET_0,
        TO_TARGET_1,
        POWER_OF_TARGET_0,
        CONTROLLER_OF_TARGET_0,
    );
    assert_eq!(
        lower::lower(&face_rec(&card)).err().as_deref(),
        Some("DamageRider::ExcessTo")
    );
}

#[test]
fn a_rider_on_a_non_object_recipient_is_refused() {
    let card = spell(
        "DealDamage",
        TARGET_0,
        r#"{"kind":"Players","args":{"kind":"All"}}"#,
        POWER_OF_TARGET_0,
        CONTROLLER_OF_TARGET_1,
    );
    assert_eq!(
        lower::lower(&face_rec(&card)).err().as_deref(),
        Some("DamageRider::ExcessTo")
    );
}
