//! `Effect::TapAnyNumber` (CR 118.12, 701.26a, 608.2c): the controller is
//! asked once for each untapped permanent of the set, taps those it says yes
//! to, and the count tapped is the bound value the rest of the body reads.
//! A set that is not a zone's refuses by name.
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

/// The untapped creatures of the controller.
fn set() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::Tapped)),
        ]),
    }
}

/// "You may tap any number of untapped creatures you control; gain that much
/// life."
fn body(set: ObjSet) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::TapAnyNumber { set, bind: 1 },
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Bound(1)),
        ],
    }
}

fn attacker(set: ObjSet) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: body(set),
        }],
        ..Card::default()
    }
}

fn ops_of(set: ObjSet) -> Vec<Opcode> {
    let row = layout::compile(&attacker(set), &Subtypes::default())
        .expect("a tap of any number in a trigger body compiles");
    row.triggers[0]
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect()
}

/// CR 118.12, 701.26a: one question per member of the loop, a tap and a count
/// behind a yes, and the life gain after the loop reads the count.
#[test]
fn each_member_is_asked_then_tapped_and_counted() {
    let ops = ops_of(set());
    let at = |op| ops.iter().position(|o| *o == op);
    let (each, may, tap, add, gain) = (
        at(Opcode::ForEachObj).expect("loops over the set"),
        at(Opcode::ChooseMay).expect("asks the controller"),
        at(Opcode::Tap).expect("taps the member"),
        at(Opcode::Add).expect("counts the member"),
        at(Opcode::GainLife).expect("reads the count"),
    );
    assert!(
        each < may && may < tap && tap < add && add < gain,
        "{ops:?}"
    );
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::ChooseMay).count(),
        1,
        "{ops:?}"
    );
}

/// A tap of any number is not a batch of taps (the answers come one at a
/// time), so no batch is opened.
#[test]
fn no_batch_wraps_the_questions() {
    let ops = ops_of(set());
    assert!(!ops.contains(&Opcode::BatchOpen), "{ops:?}");
}

/// A set that is one object, or an event group, is not a choice of any
/// number: it refuses by name.
#[test]
fn a_set_that_is_not_a_zone_refuses() {
    for s in [ObjSet::One(ObjRef::Source), ObjSet::EventGroup] {
        let e = compile(&body(s), &Subtypes::default()).err();
        assert_eq!(e.as_deref(), Some("compile:tap any number set"));
    }
}
