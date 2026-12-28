//! "You may [move] target [object]. If you do, [effect]" (CR 601.2c, 608.2c,
//! 608.2d): a move of an announced target inside an optional effect compiles,
//! where the same move as a payment's cost part refuses, since a cost never
//! targets (CR 601.2c). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect, Players, Recipient, Target, TargetKind};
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

/// CR 608.2d: "you may have this get +1/+1" isn't asked once the creature has left; with "and gain 2 life",
/// which doesn't need the creature, the form is refused by name, since the life would be lost with it.
#[test]
fn a_choice_to_change_what_may_have_left_holds_nothing_else() {
    let pump = || {
        Effect::Continuous(Continuous {
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            changes: vec![Change::Pump {
                power: Amount::Fixed(1),
                toughness: Amount::Fixed(1),
            }],
            duration: Duration::EndOfTurn,
        })
    };
    let of = |steps: Vec<Effect>| {
        let card = enters(vec![Effect::May(steps)]);
        layout::compile(&card, &Subtypes::default()).map(|_| ())
    };
    of(vec![pump()]).expect("one change compiles");
    of(vec![pump(), pump()]).expect("two changes of one object compile");
    let err = of(vec![pump(), gain()]).expect_err("a gain beside it doesn't");
    assert_eq!(err, "compile:may change what has left, and more");
}
