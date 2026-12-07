//! A doubling effect compiles to one `ADD_EFFECT` per affected object, each
//! after a read of that object's power and toughness, so the bonus is fixed as
//! the effect begins (CR 701.10b, 611.2c, 613.4c).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
use gx_prog::op::Opcode;

fn spell(on: Recipient) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: Duration::EndOfTurn,
                changes: vec![Change::Double],
                on,
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

#[test]
fn a_set_doubling_reads_each_objects_size_inside_the_loop() {
    let on = Recipient::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let row = compile(&spell(on), &Subtypes::default()).expect("compiles");
    let ops: Vec<u16> = row.ops.iter().map(|o| o.code()).collect();
    let at = |code: Opcode| {
        ops.iter()
            .position(|&o| o == code as u16)
            .expect("op present")
    };
    let (each, add, next) = (
        at(Opcode::ForEachObj),
        at(Opcode::AddEffect),
        at(Opcode::Next),
    );
    assert!(each < add && add < next, "ADD_EFFECT runs once per object");
    let gets = ops[each..add]
        .iter()
        .filter(|&&o| o == Opcode::Get as u16)
        .count();
    assert_eq!(gets, 2, "power and toughness read before each effect");
    assert!(
        !ops.contains(&(Opcode::SetAdd as u16)),
        "no shared locked set"
    );
}
