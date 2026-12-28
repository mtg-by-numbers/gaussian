//! Myriad (`gx_compile::mech::myriad`; CR 702.116a, 702.116b): each instance
//! compiles to its own `On::Attacks` (`this::SOURCE`) row, so each triggers
//! separately, whose routine asks the controller per opponent, makes the
//! copies in one batch, enters them attacking and delays their exile.

gx_alloc::install!();

use gx_compile::{filter::Subtypes, layout::compile};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;
use gx_prog::op::{Opcode, d02_ir_program_filters::Op as ProgOp};
use gx_prog::spell::{On, this};

fn creature(n: usize) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((3, 3)),
        abilities: vec![Ability::Keyword(Keyword::Myriad); n],
        ..Card::default()
    }
}

fn count(ops: &[ProgOp], code: Opcode) -> usize {
    ops.iter().filter(|o| o.opcode == code as u8).count()
}

#[test]
fn myriad_compiles_to_one_attack_trigger_per_instance() {
    let st = Subtypes::default();
    for n in [1, 2] {
        let row = compile(&creature(n), &st).expect("myriad compiles");
        assert_eq!((row.own_triggers, row.triggers.len()), (n as u8, n));
        for t in &row.triggers {
            assert_eq!((t.on, t.this), (On::Attacks, this::SOURCE));
            assert_eq!(count(&t.ops, Opcode::ChooseMay), 1);
            assert_eq!(count(&t.ops, Opcode::CreateTokenCopyTapped), 1);
            // As they enter (CR 611.3c), and its end; then the copies, and the tokens a
            // replacement adds to them (CR 614.6).
            assert_eq!(count(&t.ops, Opcode::EnterAttacking), 4);
            assert_eq!(count(&t.ops, Opcode::Delay), 1);
            assert_eq!(count(&t.ops, Opcode::BatchOpen), 1);
            assert_eq!(count(&t.ops, Opcode::BatchClose), 1);
        }
    }
}
