//! A damage spell whose source is a target object compiles: the `DEAL_DAMAGE`
//! it emits takes the source target's register as its source operand, not
//! `ctx.self` (CR 120.2, 120.3).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::ObjRef;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};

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
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

/// A two-target sorcery: `source` deals damage equal to the power of target 0
/// to target 1 (CR 120.2, 120.3).
fn spell(source: &str) -> FaceRec {
    face_rec(&format!(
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
                                        "recipients": {{"kind": "Objects", "args": {{"kind": "One", "args": {{"kind": "Target", "args": {{"slot": 1, "index": 0}}}}}}}},
                                        "amount": {{"kind": "ObjectProperty", "args": {{"property": "Power", "object": {{"kind": "Target", "args": {{"slot": 0, "index": 0}}}}, "information": "CurrentOrLastKnown"}}}},
                                        "preventable": true
                                    }}
                                }}
                            }}
                        }}]
                    }}
                }}
            }}]
        }}"#
    ))
}

#[test]
fn a_target_source_compiles_with_its_register_as_the_source() {
    let card = lower::lower(&spell(r#"{"kind":"Target","args":{"slot":0,"index":0}}"#))
        .expect("a target source lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell");
    };
    assert!(
        matches!(
            body.effects[0],
            Effect::DamageFrom {
                source: ObjRef::Target(0),
                to: Recipient::Objects(_),
                ..
            }
        ),
        "{:?}",
        body.effects[0]
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("a target source compiles");
    let damage: Vec<_> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == Opcode::DealDamage)
        .collect();
    assert_eq!(damage.len(), 1, "one DEAL_DAMAGE op: {:?}", row.ops);
    // The source is target 0's register, and the recipient target 1's.
    assert_eq!(damage[0].args[0], Arg::Reg(0), "{:?}", damage[0]);
    assert_eq!(damage[0].args[1], Arg::Reg(1), "{:?}", damage[0]);
    assert!(matches!(damage[0].args[2], Arg::Reg(_)), "{:?}", damage[0]);
}

#[test]
fn a_source_source_still_compiles_against_ctx_self() {
    let card = lower::lower(&spell(r#"{"kind":"Source"}"#)).expect("a source source lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("a source source compiles");
    let damage: Vec<_> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .filter(|i| i.op == Opcode::DealDamage)
        .collect();
    assert_eq!(damage.len(), 1);
    assert_eq!(damage[0].args[0], Arg::Ctx(Ctx::Source), "{:?}", damage[0]);
}

/// CR 120.1, 120.2: only an object can be a damage source; a target that may
/// name a player (`TargetKind::Player` or `TargetKind::Any`) must refuse
/// `compile:damage source`.
#[test]
fn damage_from_refuses_player_and_any_source_targets() {
    use gx_ir::card::Card;
    use gx_ir::effect::{Body, Players, Target, TargetKind};
    use gx_ir::filter::{CardType, Filter, ObjSet};
    use gx_ir::value::Value;

    for kind in [TargetKind::Player, TargetKind::Any] {
        let card = Card {
            types: vec![CardType::Sorcery],
            abilities: vec![Ability::Spell(Body {
                targets: vec![
                    Target {
                        kind,
                        filter: Filter::Any,
                        players: Players::All,
                    },
                    Target {
                        kind: TargetKind::Any,
                        filter: Filter::Any,
                        players: Players::All,
                    },
                ],
                effects: vec![Effect::DamageFrom {
                    source: ObjRef::Target(0),
                    to: Recipient::Objects(ObjSet::One(ObjRef::Target(1))),
                    amount: Value::Fixed(3),
                }],
            })],
            ..Card::default()
        };
        assert_eq!(
            layout::compile(&card, &Subtypes::default()).unwrap_err(),
            "compile:damage source",
            "expected refusal for source target kind {kind:?}"
        );
    }
}
