//! `Effect::Meld` and `Filter::Named` compile with no card id in the routine
//! (CR 701.42a, 701.42b): the name is the meld-partner atom the engine reads
//! through `Program::meld_pair`, and `MELD`'s card operand is 0. Invented IR.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_prog::op::{Arg, Instr, Opcode};

fn body(filter: Filter) -> Body {
    Body {
        effects: vec![Effect::Meld {
            objects: ObjSet::Zone { zone: Zone::Battlefield, players: None, filter },
            into: "Whole Stand In".into(),
        }],
        ..Default::default()
    }
}

#[test]
fn a_meld_chooses_the_named_partner_and_melds_it_with_the_source() {
    let b = body(Filter::AllOf(vec![Filter::Permanent, Filter::Named("Left Half".into())]));
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ins: Vec<Instr> = c.ops.iter().map(|&o| Instr::decode(o).expect("decodes")).collect();
    for want in [Opcode::Load, Opcode::ChooseObj, Opcode::ForEachIn, Opcode::Meld] {
        assert!(ins.iter().any(|i| i.op == want), "{want:?} in {:?}", ins.iter().map(|i| i.op).collect::<Vec<_>>());
    }
    let meld = ins.iter().find(|i| i.op == Opcode::Meld).expect("a MELD");
    assert_eq!(meld.args[2], Arg::Imm(0), "the card the pair makes is the program's, not named");
}

#[test]
fn a_meld_over_a_set_that_names_no_card_refuses() {
    let b = body(Filter::Permanent);
    assert_eq!(
        routine::compile(&b, &Subtypes::default()).err().as_deref(),
        Some("engine:meld without a partner")
    );
}
