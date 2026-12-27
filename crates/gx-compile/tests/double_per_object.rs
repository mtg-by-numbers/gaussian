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

fn spell(on: Recipient, power: u8, toughness: u8) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: Duration::EndOfTurn,
                changes: vec![Change::Times { power, toughness }],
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
    let row = compile(&spell(on, 2, 2), &Subtypes::default()).expect("compiles");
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

/// "Double its power" reads the power alone, and tripling adds twice each size (CR 701.11b). No
/// `MAX` holds the number at 0: a negative size goes further down (CR 701.10c, 701.11c).
#[test]
fn one_side_reads_one_size_and_tripling_multiplies_both() {
    for (power, toughness, gets, muls) in [(2, 1, 1, 0), (1, 2, 1, 0), (3, 3, 2, 2)] {
        let on = Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        });
        let row = compile(&spell(on, power, toughness), &Subtypes::default()).expect("compiles");
        let count = |code: Opcode| row.ops.iter().filter(|o| o.code() == code as u16).count();
        let found = (count(Opcode::Get), count(Opcode::Mul), count(Opcode::Max));
        assert_eq!(found, (gets, muls, 0), "{power} and {toughness} times");
    }
}
