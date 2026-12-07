//! "You may [move] target [object]. If you do, [effect]" (CR 601.2c, 608.2c,
//! 608.2d): a move of an announced target inside an optional effect compiles,
//! where the same move as a payment's cost part refuses, since a cost never
//! targets (CR 601.2c). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;
use gx_ir::value::Value;

fn one_target() -> ObjSet {
    ObjSet::One(ObjRef::Target(0))
}

fn enters(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Graveyard),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2))
}

/// CR 608.2d: the optional move of the target and the life it gates compile.
#[test]
fn a_may_move_of_the_target_compiles() {
    let card = enters(vec![Effect::May(vec![
        Effect::Move(one_target(), Destination::Exile),
        gain(),
    ])]);
    layout::compile(&card, &Subtypes::default()).expect("the optional move of a target compiles");
}

/// CR 601.2c: the same move as a payment's cost part names a target and
/// refuses.
#[test]
fn the_move_as_a_payment_names_a_target() {
    let pay = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Move {
                set: one_target(),
                count: 1,
                to: Destination::Exile,
            }],
        },
    }));
    let err = layout::compile(&enters(vec![pay]), &Subtypes::default())
        .expect_err("a payment never targets");
    assert_eq!(err, "engine:cost names a target");
}
