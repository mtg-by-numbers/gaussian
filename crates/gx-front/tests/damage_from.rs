//! A `DealDamage` whose `source` is a target object lowers to
//! `Effect::DamageFrom { source: Target(i), .. }`: that object deals the
//! damage itself, so its colour, deathtouch and lifelink apply (CR 120.2,
//! 120.3). `source: Source` keeps `Effect::Damage`, and any other source shape
//! stays refused.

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

/// The card JSON of a two-target sorcery whose one instruction is
/// `DealDamage` with the given `source`, `recipients` and `amount` bodies.
fn spell(source: &str, recipients: &str, amount: &str) -> String {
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
                                    "kind": "DealDamage",
                                    "args": {{
                                        "source": {source},
                                        "recipients": {recipients},
                                        "amount": {amount},
                                        "preventable": true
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

fn effects(source: &str) -> Vec<Effect> {
    let f = face_rec(&spell(source, TO_TARGET_1, POWER_OF_TARGET_0));
    let card = lower::lower(&f).expect("the spell lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell");
    };
    body.effects.clone()
}

const TARGET_0: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
const TO_TARGET_1: &str = r#"{"kind":"Objects","args":{"kind":"One","args":{"kind":"Target","args":{"slot":1,"index":0}}}}"#;
const POWER_OF_TARGET_0: &str = r#"{"kind":"ObjectProperty","args":{"property":"Power","object":{"kind":"Target","args":{"slot":0,"index":0}},"information":"CurrentOrLastKnown"}}"#;

#[test]
fn a_target_source_lowers_to_damage_from() {
    assert_eq!(
        effects(TARGET_0),
        vec![Effect::DamageFrom {
            source: ObjRef::Target(0),
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }]
    );
}

#[test]
fn a_source_source_keeps_damage() {
    assert_eq!(
        effects(r#"{"kind":"Source"}"#),
        vec![Effect::Damage {
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }]
    );
}

const NOT_PREVENTABLE: (&str, &str) = (r#""preventable": true"#, r#""preventable": false"#);

fn unpreventable_effects(source: &str, recipients: &str) -> Result<Vec<Effect>, String> {
    let body =
        spell(source, recipients, POWER_OF_TARGET_0).replace(NOT_PREVENTABLE.0, NOT_PREVENTABLE.1);
    let card = lower::lower(&face_rec(&body))?;
    let Ability::Spell(b) = &card.abilities[0] else {
        panic!("expected a spell");
    };
    Ok(b.effects.clone())
}

/// CR 615.12: "the damage can't be prevented" wraps the damage effect.
#[test]
fn an_unpreventable_target_source_lowers_wrapped() {
    assert_eq!(
        unpreventable_effects(TARGET_0, TO_TARGET_1).unwrap(),
        vec![Effect::Unpreventable(Box::new(Effect::DamageFrom {
            source: ObjRef::Target(0),
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }))]
    );
}

#[test]
fn an_unpreventable_source_source_lowers_wrapped() {
    assert_eq!(
        unpreventable_effects(r#"{"kind":"Source"}"#, TO_TARGET_1).unwrap(),
        vec![Effect::Unpreventable(Box::new(Effect::Damage {
            to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
            amount: Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        }))]
    );
}

/// A union of recipients is one simultaneous batch the wrapper does not
/// enter: it stays refused, by name, for either kind of source.
#[test]
fn an_unpreventable_union_stays_refused() {
    let union = format!(r#"{{"kind":"Union","args":[{TO_TARGET_1},{TO_TARGET_1}]}}"#);
    assert_eq!(
        unpreventable_effects(r#"{"kind":"Source"}"#, &union)
            .err()
            .as_deref(),
        Some("shape:unpreventable damage union")
    );
    assert_eq!(
        unpreventable_effects(TARGET_0, &union).err().as_deref(),
        Some("shape:damage source")
    );
}

#[test]
fn an_attached_source_stays_refused() {
    let attached = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;
    assert_eq!(
        lower::lower(&face_rec(&spell(attached, TO_TARGET_1, POWER_OF_TARGET_0)))
            .err()
            .as_deref(),
        Some("shape:damage source")
    );
}

/// Issue #1460 item 44 (CR 400.2, 400.7e, 406.2): a self zone-change trigger
/// whose destination is a hidden zone (`Library` or `Hand`) must not enable
/// `SELF_MOVED_TO`, so an `EventDestination` query in its filter keeps its
/// `ObjectRef::Query` refusal instead of lowering to `ObjRef::SourceCard`.
#[test]
fn hidden_zone_self_move_trigger_does_not_lower_source_card() {
    for dest in ["Library", "Hand"] {
        let card = format!(
            r#"{{
                "characteristics": {{
                    "card_types": ["Artifact"],
                    "supertypes": [],
                    "subtypes": [],
                    "mana_cost": [{{"Generic": 2}}]
                }},
                "abilities": [{{
                    "kind": "Triggered",
                    "args": {{
                        "intervening_if": null,
                        "limits": {{}},
                        "announcement": {{
                            "modes": null,
                            "targets": [{{
                                "chooser": null,
                                "constraints": [],
                                "count": {{"Exactly": {{"args": 1, "kind": "Constant"}}}},
                                "distribute": null,
                                "filter": {{"kind": "AllOf", "args": [
                                    {{"kind": "CardType", "args": "Artifact"}},
                                    {{"kind": "Not", "args": {{"kind": "SameObject", "args": {{"kind": "Query", "args": {{
                                        "index": 0,
                                        "objects": {{"kind": "InZone", "args": {{
                                            "objects": {{"kind": "One", "args": {{"kind": "EventDestination"}}}},
                                            "zone": "{dest}"
                                        }}}}
                                    }}}}}}}}
                                ]}},
                                "kind": {{"Object": {{"kind": "Card", "zones": ["{dest}"]}}}},
                                "players": null,
                                "slot": 0
                            }}]
                        }},
                        "body": {{"instructions": [{{
                            "kind": "Effect",
                            "args": {{
                                "result": 4294967295,
                                "operation": {{"kind": "Move", "args": {{
                                    "destination": {{"OwnersHand": {{"counters": [], "states": []}}}},
                                    "objects": {{"kind": "One", "args": {{"kind": "Target", "args": {{"index": 0, "slot": 0}}}}}},
                                    "qualifiers": []
                                }}}}
                            }}
                        }}]}},
                        "event": {{"ZoneChange": {{
                            "from": "Battlefield",
                            "objects": {{"kind": "SameObject", "args": {{"kind": "Source"}}}},
                            "to": "{dest}"
                        }}}}
                    }}
                }}]
            }}"#
        );
        assert_eq!(
            lower::lower(&face_rec(&card)).err().as_deref(),
            Some("ObjectRef::Query"),
            "hidden destination {dest} must not lower EventDestination to SourceCard"
        );
    }
}
