//! A trailing spell target read only when the spell is kicked compiles as a
//! kicked-only slot, chosen only when kicked (CR 702.33g, 601.2c); the shapes
//! that cannot be gated stay refused; targets required whether or not the spell
//! is kicked compile as plain slots.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;

fn cost() -> Option<ManaCost> {
    Some(ManaCost {
        generic: 1,
        ..ManaCost::default()
    })
}

fn creature_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn spell(targets: Vec<Target>, effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: cost(),
        abilities: vec![Ability::Spell(Body {
            targets,
            effects,
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn destroy_target(i: u8) -> Effect {
    Effect::Destroy(ObjSet::One(ObjRef::Target(i)))
}

fn damage_target(i: u8, n: i32) -> Effect {
    Effect::Damage {
        to: Recipient::Target(i),
        amount: Value::Fixed(n),
    }
}

fn draw_you(n: i32) -> Effect {
    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

#[test]
fn kicked_only_target_compiles_as_kicked_only_slot() {
    let card = spell(
        vec![creature_target()],
        vec![
            draw_you(1),
            Effect::If {
                cond: Cond::Kicked,
                then: vec![destroy_target(0)],
                otherwise: Vec::new(),
            },
        ],
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("kicked-only slot compiles");
    assert_eq!(row.targets.len(), 1);
    assert!(row.targets[0].kicked_only, "read only when kicked");
}

#[test]
fn kicked_only_target_refuses_for_kicked_with() {
    let card = spell(
        vec![creature_target()],
        vec![
            draw_you(1),
            Effect::If {
                cond: Cond::KickedWith(0),
                then: vec![destroy_target(0)],
                otherwise: Vec::new(),
            },
        ],
    );
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).unwrap_err(),
        "engine:kicked target with"
    );
}

#[test]
fn kicked_only_target_refuses_in_otherwise_of_not_kicked() {
    let card = spell(
        vec![creature_target()],
        vec![
            draw_you(1),
            Effect::If {
                cond: Cond::Not(Box::new(Cond::Kicked)),
                then: Vec::new(),
                otherwise: vec![destroy_target(0)],
            },
        ],
    );
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).unwrap_err(),
        "compile:kicked target outside kick"
    );
}

#[test]
fn second_kicked_only_target_beside_unconditional_target_is_the_kicked_only_slot() {
    let card = spell(
        vec![creature_target(), creature_target()],
        vec![Effect::If {
            cond: Cond::Kicked,
            then: vec![damage_target(0, 4), destroy_target(1)],
            otherwise: vec![damage_target(0, 2)],
        }],
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("trailing slot compiles");
    assert!(!row.targets[0].kicked_only, "read in both branches");
    assert!(row.targets[1].kicked_only, "read only when kicked");
}

#[test]
fn target_used_in_both_kicked_and_unkicked_branches_compiles() {
    let card = spell(
        vec![creature_target()],
        vec![Effect::If {
            cond: Cond::Kicked,
            then: vec![damage_target(0, 4)],
            otherwise: vec![damage_target(0, 2)],
        }],
    );
    layout::compile(&card, &Subtypes::default())
        .expect("target required in both branches compiles");
}

#[test]
fn target_used_unconditionally_before_kicked_branch_compiles() {
    let card = spell(
        vec![creature_target()],
        vec![
            damage_target(0, 2),
            Effect::If {
                cond: Cond::Kicked,
                then: vec![destroy_target(0)],
                otherwise: Vec::new(),
            },
        ],
    );
    layout::compile(&card, &Subtypes::default())
        .expect("target used outside kicked branch compiles");
}

#[test]
fn kicked_spell_without_targets_compiles() {
    let card = spell(
        Vec::new(),
        vec![
            draw_you(1),
            Effect::If {
                cond: Cond::Kicked,
                then: vec![draw_you(2)],
                otherwise: Vec::new(),
            },
        ],
    );
    layout::compile(&card, &Subtypes::default()).expect("targetless kicked spell compiles");
}
