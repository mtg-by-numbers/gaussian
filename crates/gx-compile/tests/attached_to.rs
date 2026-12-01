//! Compilation of attached-to static abilities (CR 301.5, 303.4, 613.1b) and
//! issue #368 (`engine:static control scope` refusal label for non-attached
//! control changes).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics::{self, Op};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};

fn face(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json::parse(card_json.as_bytes()).expect("card json"),
    }
}

#[test]
fn attached_control_static_compiles_with_attached_scope() {
    let f = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Generic": 2}, {"Color": "Blue"}, {"Color": "Blue"}]
            },
            "abilities": [
                {"kind": "Enchant", "args": {"hosts": {"Permanents": {"kind": "CardType", "args": "Creature"}}}},
                {
                    "kind": "Static",
                    "args": {
                        "kind": "Ordinary",
                        "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}},
                        "changes": [
                            {"kind": "SetController", "args": {"kind": "AbilityController"}}
                        ]
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&f).expect("control aura lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("control aura compiles");
    assert_eq!(row.statics.len(), 1);
    assert_eq!(row.statics[0].parts.len(), 1);
    assert_eq!(row.statics[0].parts[0].op, Op::Control);
    assert!(row.statics[0].parts[0].scope.attached);
    assert!(!row.statics[0].parts[0].scope.self_only);
}

#[test]
fn non_attached_control_static_refuses_as_control_scope() {
    let st = Subtypes::default();

    // Issue #368: Change::Control on a non-attached scope must refuse as
    // `engine:static control scope`, not `engine:static amount`.
    let on_self = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Control],
    };
    assert_eq!(
        statics::row(&on_self, &st).unwrap_err(),
        "engine:static control scope"
    );

    let on_set = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![Change::Control],
    };
    assert_eq!(
        statics::row(&on_set, &st).unwrap_err(),
        "engine:static control scope"
    );

    // Pump with X still refuses as `engine:static amount`.
    let x_pump = StaticAbility {
        scope: Scope::Attached,
        changes: vec![Change::Pump {
            power: Amount::X,
            toughness: Amount::Fixed(0),
        }],
    };
    assert_eq!(
        statics::row(&x_pump, &st).unwrap_err(),
        "engine:static amount"
    );
}
