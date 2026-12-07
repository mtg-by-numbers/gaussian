//! Compiling `Effect::ChooseAmong` (CR 608.2d): one `CHOOSE_VALUE` that offers
//! the lists as numbered options ("the colour of your choice" is five, CR
//! 105.1), each list compiled once behind its option's test; fewer than two
//! or more than `OPTION_MAX` lists refuse.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, OPTION_BASE, Opcode};

fn sorcery_with(effect: Effect) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn gain(n: i32) -> Vec<Effect> {
    vec![Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(n),
    )]
}

fn lists(n: i32) -> Effect {
    Effect::ChooseAmong((1..=n).map(gain).collect())
}

/// Five lists are five numbered options of one decision, each list compiled once.
#[test]
fn five_lists_are_one_five_option_decision() {
    let row = layout::compile(&sorcery_with(lists(5)), &Subtypes::default())
        .expect("ChooseAmong compiles");
    let ops: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), 1, "one decision: {ops:?}");
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 5), "five options");
    assert!(ops.iter().all(|i| i.op != Opcode::ChooseMay), "no yes/no");
    assert_eq!(
        ops.iter().filter(|i| i.op == Opcode::GainLife).count(),
        5,
        "each list once"
    );
}

/// One list or more lists than the decision offers refuse.
#[test]
fn too_few_or_too_many_lists_refuse() {
    for n in [1, 9] {
        let r = layout::compile(&sorcery_with(lists(n)), &Subtypes::default());
        assert!(r.is_err(), "{n} lists refuse");
    }
}
