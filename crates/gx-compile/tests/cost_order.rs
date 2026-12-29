//! CR 601.2h, 118.3, 602.2b: the engine pays an activation's non-mana legs by
//! index, so a leg that takes the source out of play ("sacrifice this", "exile
//! this", "return this to its owner's hand") is compiled after every leg that
//! needs the source ("remove a counter from this"); the printed order would
//! leave the later leg with no source. Every other leg keeps its printed order.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Destination};
use gx_ir::filter::{CardType, ObjRef, ObjSet};
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn sac_self() -> CostPart {
    CostPart::Sacrifice {
        set: ObjSet::One(ObjRef::Source),
        count: 1,
    }
}

fn remove_counter() -> CostPart {
    CostPart::RemoveCounters {
        from: ObjSet::One(ObjRef::Source),
        counter: Some(Counter::Charge),
        count: Value::Fixed(1),
    }
}

fn kinds(parts: Vec<CostPart>) -> Vec<u8> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts },
            limits: Limits::default(),
            body: Body::default(),
        }],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let [a] = row.abilities.as_slice() else {
        panic!("one ability, got {}", row.abilities.len());
    };
    a.legs.iter().map(|l| l.kind).collect()
}

#[test]
fn a_sacrifice_of_this_is_paid_after_a_counter_removal() {
    assert_eq!(
        kinds(vec![sac_self(), remove_counter()]),
        [leg::REMOVE_COUNTERS_SELF, leg::SACRIFICE_SELF]
    );
}

#[test]
fn an_exile_of_this_is_paid_after_a_counter_removal() {
    let exile = CostPart::Move {
        set: ObjSet::One(ObjRef::Source),
        count: 1,
        to: Destination::Exile,
    };
    assert_eq!(
        kinds(vec![exile, remove_counter()]),
        [
            leg::REMOVE_COUNTERS_SELF,
            gx_prog::spell_legs::MOVE_SELF_EXILE
        ]
    );
}

#[test]
fn other_legs_keep_their_printed_order() {
    let life = CostPart::PayLife(Value::Fixed(2));
    assert_eq!(
        kinds(vec![sac_self(), life.clone()]),
        [leg::LIFE, leg::SACRIFICE_SELF]
    );
    assert_eq!(
        kinds(vec![
            CostPart::Mana(ManaCost::default()),
            remove_counter(),
            life
        ]),
        [leg::REMOVE_COUNTERS_SELF, leg::LIFE]
    );
}
