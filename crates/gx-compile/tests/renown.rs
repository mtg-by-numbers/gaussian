//! `Mechanic::Renown` lowering and compilation (CR 702.112a, 702.112b, 702.112c):
//! renown N is one combat-damage trigger whose intervening "if it isn't
//! renowned" is `Cond::Not(Renowned)`, with N +1/+1 counters and the
//! designation. The cards are invented IR (a constant 2).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::{self, assemble_text};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;
use gx_prog::filter::cmp;
use gx_prog::spell::{On, cond};

fn face(amount: &str) -> FaceRec {
    let text = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Human"],
                "mana_cost": [{{"Generic": 1}}, {{"Color": "White"}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [{{
                "kind": "WithPresentation",
                "args": {{
                    "label": null,
                    "reminder": true,
                    "ability": {{
                        "kind": "Mechanic",
                        "args": {{
                            "mechanic": "Renown",
                            "amount": {amount},
                            "cost": null,
                            "filter": null
                        }}
                    }}
                }}
            }}]
        }}"#
    );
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
        card: json::parse(text.as_bytes()).expect("valid json"),
    }
}

/// Renown 2 lowers to the combat-damage trigger and compiles to a row that
/// tests "not renowned" when the damage is dealt.
#[test]
fn renown_lowers_and_compiles() {
    let card = lower::lower(&face(r#"{"kind": "Constant", "args": 2}"#)).expect("renown lowers");
    assert_eq!(card.abilities.len(), 1);
    let Ability::Triggered { event, body } = &card.abilities[0] else {
        panic!("expected a triggered ability");
    };
    assert_eq!(
        *event,
        TriggerEvent::Damage(Box::new(DamageEvent {
            sources: Filter::SameObject(ObjRef::Source),
            recipients: Recipients::Players(PlayerSet::All),
            kind: gx_ir::dmgtrig::DamageKind::Combat,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        }))
    );
    assert_eq!(
        body.effects,
        vec![
            Effect::Intervening(Cond::Not(Box::new(Cond::Renowned))),
            Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                counter: Counter::PlusOne,
                count: Num::Fixed(2),
            },
            Effect::BecomeRenowned(ObjSet::One(ObjRef::Source)),
        ]
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("renown compiles");
    assert_eq!(row.triggers.len(), 1);
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Damage);
    assert_eq!(tr.cond.kind, cond::RENOWNED);
    assert_eq!(tr.cond.cmp, cmp::EQ);
    assert_eq!(tr.cond.value, 0, "the row wants the designation unset");
}

/// The designation is one `DESIGNATE` of the renowned id on the source (CR
/// 702.112b), and the resolution re-test reads it with a `GET` (CR 603.4,
/// 702.112c).
#[test]
fn the_routine_designates_and_retests() {
    let compile = |effects| {
        routine::compile(
            &Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
            &Subtypes::default(),
        )
        .expect("compiles")
    };
    let set = compile(vec![Effect::BecomeRenowned(ObjSet::One(ObjRef::Source))]);
    let want = assemble_text(&format!(
        "DESIGNATE ctx.self, #{}, #0\nRET",
        routine::renowned::OBJ_RENOWNED
    ))
    .expect("expected ops");
    assert_eq!(format!("{:?}", set.ops), format!("{want:?}"));

    let guarded = compile(vec![
        Effect::Intervening(Cond::Not(Box::new(Cond::Renowned))),
        Effect::BecomeRenowned(ObjSet::One(ObjRef::Source)),
    ]);
    let get = assemble_text(&format!(
        "GET r0, ctx.self, #{}\nRET",
        gx_prog::filter::prop::RENOWNED
    ))
    .expect("expected ops")[0]
        .code();
    assert!(
        guarded.ops.iter().any(|o| o.code() == get),
        "the routine re-reads the designation"
    );
}

/// A non-constant or zero amount refuses by the mechanic's name.
#[test]
fn a_variable_amount_refuses() {
    assert_eq!(
        lower::lower(&face(r#"{"kind": "AnnouncedX"}"#)).unwrap_err(),
        "engine:mechanic Renown"
    );
    assert_eq!(
        lower::lower(&face(r#"{"kind": "Constant", "args": 0}"#)).unwrap_err(),
        "engine:mechanic Renown"
    );
}
