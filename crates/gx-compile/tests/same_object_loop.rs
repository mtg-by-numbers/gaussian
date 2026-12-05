//! `Filter::Not(SameObject(Target(i)))` in routine object-set loops
//! (CR 109.2, 608.2c): peels negated object-identity filters from routine
//! sets into a runtime `EQ` + `JUMP_IF_NOT` over the loop variable's skip and
//! the `JUMP` past the body that a dead member takes (CR 608.2b).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::op::Opcode;

fn sorcery(body: Body) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost {
            pips: [0, 0, 1, 0, 0, 0],
            generic: 3,
            x: 0,
            flex: gx_ir::cost::FlexList::EMPTY,
        }),
        pt: None,
        abilities: vec![Ability::Spell(body)],
    }
}

#[test]
fn destroy_all_creatures_other_than_two_targets_compiles() {
    let card = sorcery(Body {
        targets: vec![
            Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            },
            Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Land),
                players: Players::All,
            },
        ],
        effects: vec![Effect::Destroy(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
                    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(1)))),
                ]),
            ]),
        })],
    });
    let row = layout::compile(&card, &Subtypes::default()).expect("same-object destroy compiles");
    let eqs = row
        .ops
        .iter()
        .filter(|o| o.opcode == Opcode::Eq as u8)
        .count();
    let passes = row
        .ops
        .iter()
        .filter(|o| o.opcode == Opcode::JumpIfNot as u8)
        .count();
    let skips = row
        .ops
        .iter()
        .filter(|o| o.opcode == Opcode::Jump as u8)
        .count();
    assert_eq!(eqs, 2, "expected one EQ skip per excluded target");
    assert_eq!(
        passes, 2,
        "expected one JUMP_IF_NOT past the skip per target"
    );
    assert_eq!(skips, 2, "expected one JUMP past the body per target");
}

#[test]
fn continuous_effect_excluding_target_compiles() {
    let card = sorcery(Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
            players: Players::All,
        }],
        effects: vec![Effect::Continuous(Continuous {
            duration: gx_ir::continuous::Duration::EndOfTurn,
            on: Recipient::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
                ]),
            }),
            changes: vec![Change::Pump {
                power: Amount::Fixed(1),
                toughness: Amount::Fixed(1),
            }],
        })],
    });
    let row = layout::compile(&card, &Subtypes::default()).expect("same-object pump compiles");
    assert!(row.ops.iter().any(|o| o.opcode == Opcode::Eq as u8));
    assert!(row.ops.iter().any(|o| o.opcode == Opcode::SetAdd as u8));
}

#[test]
fn count_excluding_target_compiles() {
    let card = sorcery(Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
                ]),
            })),
        )],
    });
    let row = layout::compile(&card, &Subtypes::default()).expect("same-object count compiles");
    assert!(row.ops.iter().any(|o| o.opcode == Opcode::Eq as u8));
    assert!(row.ops.iter().any(|o| o.opcode == Opcode::GainLife as u8));
}

#[test]
fn target_filter_with_same_object_target_reads_the_earlier_target() {
    let card = sorcery(Body {
        targets: vec![
            Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            },
            Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
                ]),
                players: Players::All,
            },
        ],
        effects: vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))],
    });
    // CR 115.3: a later target's filter naming an earlier one compiles to the
    // `TARGET_REF` atom (`tests/another_target.rs` has its shapes and refusals).
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    assert_ne!(
        row.targets[1].filter.needs & gx_prog::filter::needs::TARGETS,
        0
    );
}
