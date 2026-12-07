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
        cond: None,
    };
    assert_eq!(
        statics::row(&on_self, &st, &mut Vec::new()).unwrap_err(),
        "engine:static control scope"
    );

    let on_set = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![Change::Control],
        cond: None,
    };
    assert_eq!(
        statics::row(&on_set, &st, &mut Vec::new()).unwrap_err(),
        "engine:static control scope"
    );

    // Pump with X still refuses as `engine:static amount`.
    let x_pump = StaticAbility {
        scope: Scope::Attached,
        changes: vec![Change::Pump {
            power: Amount::X,
            toughness: Amount::Fixed(0),
        }],
        cond: None,
    };
    assert_eq!(
        statics::row(&x_pump, &st, &mut Vec::new()).unwrap_err(),
        "engine:static amount"
    );
}

#[test]
fn attached_to_trigger_and_routine_and_target_compile() {
    // 1. Trigger subject filter: whenever enchanted creature attacks, draw a card.
    let trig_aura = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Blue"}]
            },
            "abilities": [
                {"kind": "Enchant", "args": {"hosts": {"Permanents": {"kind": "CardType", "args": "Creature"}}}},
                {
                    "kind": "Triggered",
                    "args": {
                        "event": {"Object": {
                            "event": "Attacks",
                            "objects": {"kind": "SameObject", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}
                        }},
                        "body": {"instructions": [{
                            "kind": "Effect",
                            "args": {"operation": {
                                "kind": "Draw",
                                "args": {
                                    "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                                    "amount": {"kind": "Constant", "args": 1}
                                }
                            }}
                        }]}
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&trig_aura).expect("attached trigger aura lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("attached trigger aura compiles");
    assert_eq!(row.triggers.len(), 1);
    assert!(!row.triggers[0].filter.is_any());

    // 2. Activated ability: destroy enchanted creature (routine GET #ATTACHED).
    let act_aura = face(
        r#"{
            "characteristics": {
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": ["Aura"],
                "mana_cost": [{"Color": "Black"}]
            },
            "abilities": [
                {"kind": "Enchant", "args": {"hosts": {"Permanents": {"kind": "CardType", "args": "Creature"}}}},
                {
                    "kind": "Activated",
                    "args": {
                        "origin": "Ordinary",
                        "cost": {"parts": ["TapSymbol"]},
                        "limits": {"once": false},
                        "body": {"instructions": [{
                            "kind": "Effect",
                            "args": {"operation": {
                                "kind": "Destroy",
                                "args": {"objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}}
                            }}
                        }]}
                    }
                }
            ]
        }"#,
    );
    let card = lower::lower(&act_aura).expect("attached destroy aura lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("attached destroy aura compiles");
    assert_eq!(row.abilities.len(), 1);
    assert!(row.abilities[0].ops.len() >= 3);
}

#[test]
fn attached_to_filter_atom_damage_target_count_and_owner_loop_compile() {
    use gx_compile::{dmgtrig, filter, routine};
    use gx_ir::ability::TriggerEvent;
    use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
    use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
    use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
    use gx_ir::flow::Cond as IrCond;
    use gx_ir::value::Value;
    use gx_prog::filter::{Candidate, FilterCx, atom, cmp};
    use gx_prog::spell::cond;

    let st = Subtypes::default();

    // Filter atom EQ / NE for SameObject(AttachedToSource).
    let eq_f = filter::compile(
        &Filter::SameObject(ObjRef::AttachedToSource),
        filter::Site::Other,
        &st,
    )
    .expect("attached EQ compiles");
    assert!(eq_f.reads_attached());
    assert_eq!(eq_f.atoms_n, 1);
    assert_eq!(eq_f.atoms[0].kind, atom::ATTACHED);
    assert_eq!(eq_f.atoms[0].cmp, cmp::EQ);

    let ne_f = filter::compile(
        &Filter::Not(Box::new(Filter::SameObject(ObjRef::AttachedToSource))),
        filter::Site::Other,
        &st,
    )
    .expect("attached NE compiles");
    assert!(ne_f.reads_attached());
    assert_eq!(ne_f.atoms[0].kind, atom::ATTACHED);
    assert_eq!(ne_f.atoms[0].cmp, cmp::NE);

    let host = Candidate {
        obj: 0x0001_0005,
        ..Candidate::default()
    };
    let other = Candidate {
        obj: 0x0001_0006,
        ..Candidate::default()
    };
    let cx_attached = FilterCx {
        controller: 0,
        source: 0x0001_0007,
        attached: host.obj,
        source_card: 0,
        ..FilterCx::default()
    };
    let cx_unattached = FilterCx {
        controller: 0,
        source: 0x0001_0007,
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
    };
    assert!(gx_prog::filter::test(&eq_f, &host, &cx_attached));
    assert!(!gx_prog::filter::test(&eq_f, &other, &cx_attached));
    assert!(!gx_prog::filter::test(&eq_f, &host, &cx_unattached));
    assert!(!gx_prog::filter::test(&ne_f, &host, &cx_attached));
    assert!(gx_prog::filter::test(&ne_f, &other, &cx_attached));
    assert!(gx_prog::filter::test(&ne_f, &host, &cx_unattached));

    // Damage trigger: attached creature deals combat damage to a creature.
    let dmg = DamageEvent {
        combat_only: true,
        sources: Filter::SameObject(ObjRef::AttachedToSource),
        recipients: Recipients::Objects(Filter::Type(CardType::Creature)),
        subject: Subject::Source,
        per: Per::SourceRecipient,
    };
    let (_, seat_bits, obj_f) = dmgtrig::row(&dmg).expect("attached combat damage to creature");
    assert_ne!(seat_bits & dmgtrig::bits::SRC_ATTACHED, 0);
    assert_ne!(seat_bits & dmgtrig::bits::ON_RECIPIENT, 0);
    assert_eq!(*obj_f, Filter::Type(CardType::Creature));

    // Intervening-if condition on AttachedToSource.
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            players: Players::All,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::AttachedToSource))),
            ]),
        }],
        effects: vec![
            Effect::Intervening(IrCond::Is(ObjRef::AttachedToSource, Filter::Tapped)),
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
        ],
        ..Default::default()
    };
    let trig = layout::trigger_row(
        &TriggerEvent::Attacks(Filter::SameObject(ObjRef::AttachedToSource)),
        &body,
        &st,
    )
    .expect("trigger with attached target + intervening-if compiles");
    assert_eq!(trig.cond.kind, cond::ATTACHED);
    assert!(trig.targets[0].filter.reads_attached());

    // Routine: count creatures other than attached creature + exile attached controller's graveyard.
    let count_and_gy = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::GainLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource)),
                Value::Count(Box::new(ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Type(CardType::Creature),
                        Filter::Not(Box::new(Filter::SameObject(ObjRef::AttachedToSource))),
                    ]),
                })),
            ),
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::ControllerOf(
                        ObjRef::AttachedToSource,
                    ))),
                    filter: Filter::Card,
                },
                Destination::Exile,
            ),
        ],
        ..Default::default()
    };
    let compiled = routine::compile(&count_and_gy, &st).expect("routine compiles");
    assert!(!compiled.ops.is_empty());
}

/// CR 603.4: a negated intervening-if object test compiles the negation into
/// `TEST`'s filter constant rather than emitting `EQ r, r, #0`, so a gone or
/// unattached object fails at resolution just as at trigger time.
#[test]
fn negated_attached_condition_compiles_into_the_filter() {
    use gx_compile::{filter, routine};
    use gx_ir::ability::TriggerEvent;
    use gx_ir::effect::{Body, Effect};
    use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
    use gx_ir::flow::Cond as IrCond;
    use gx_ir::value::Value;
    use gx_prog::filter::Filter as ProgFilter;
    use gx_prog::op::{Arg, Instr, Opcode};
    use gx_prog::spell::cond;

    let st = Subtypes::default();
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(IrCond::Not(Box::new(IrCond::Is(
                ObjRef::AttachedToSource,
                Filter::Tapped,
            )))),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(3)),
        ],
        ..Default::default()
    };

    let trig = layout::trigger_row(
        &TriggerEvent::Attacks(Filter::SameObject(ObjRef::AttachedToSource)),
        &body,
        &st,
    )
    .expect("trigger with negated attached intervening-if compiles");
    let want = filter::compile(
        &Filter::Not(Box::new(Filter::Tapped)),
        filter::Site::Other,
        &st,
    )
    .expect("Not(Tapped) compiles");
    assert_eq!(trig.cond.kind, cond::ATTACHED);
    assert_eq!(trig.cond.filter, want);

    let compiled = routine::compile(&body, &st).expect("routine compiles");
    let ops: Vec<Instr> = compiled
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op"))
        .collect();
    let test_idx = ops
        .iter()
        .position(|ins| ins.op == Opcode::Test)
        .expect("routine contains TEST");
    let test_ins = &ops[test_idx];
    let Arg::Imm(at) = test_ins.args[1] else {
        panic!("expected filter immediate in TEST, got {test_ins:?}");
    };
    let got = ProgFilter::decode(&compiled.words[usize::from(at) - compiled.adds.len()..])
        .expect("TEST filter decodes")
        .with_reads();
    assert_eq!(got, want, "TEST filter must decode to Not(Tapped)");
    assert!(
        !ops[test_idx + 1..].iter().any(|ins| {
            ins.op == Opcode::Eq
                && ins.args[0] == test_ins.args[0]
                && ins.args[1] == test_ins.args[0]
                && ins.args[2] == Arg::Imm(0)
        }),
        "must not emit `EQ r, r, #0` after TEST: {ops:?}"
    );
}
