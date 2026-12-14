//! Compiling `Effect::ChooseOne` (CR 608.2d, 700.2): one `CHOOSE_VALUE` that
//! offers the lists as numbered options, never a yes-or-no `CHOOSE_MAY`; around
//! an `Effect::May` the same op also offers "neither" as its last option.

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

fn ops(card: &Card) -> Vec<Instr> {
    let row = layout::compile(card, &Subtypes::default()).expect("ChooseOne compiles");
    row.ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect()
}

/// Two lists are two numbered options of one `CHOOSE_VALUE`, with no `CHOOSE_MAY`.
#[test]
fn a_choice_of_two_lists_is_one_two_option_decision() {
    let card = sorcery_with(Effect::ChooseOne(Box::new([gain(1), gain(2)])));
    let ops = ops(&card);
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), 1, "one decision: {ops:?}");
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 2), "two options");
    assert!(ops.iter().all(|i| i.op != Opcode::ChooseMay), "no yes/no");
    assert_eq!(
        ops.iter().filter(|i| i.op == Opcode::GainLife).count(),
        2,
        "both lists are compiled"
    );
}

/// "You may choose one": one decision with a third option, "neither".
#[test]
fn a_may_around_the_choice_adds_neither_to_the_same_decision() {
    let card = sorcery_with(Effect::May(vec![Effect::ChooseOne(Box::new([
        gain(1),
        gain(2),
    ]))]));
    let ops = ops(&card);
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), 1, "one decision: {ops:?}");
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 3), "A, B, neither");
    assert!(ops.iter().all(|i| i.op != Opcode::ChooseMay), "no yes/no");
}

/// CR 118.3, 118.12: a payment in each list, then "if you paid the first": the
/// list not taken writes 0 into its payment's result, so no earlier value of
/// that register is read as a payment made.
#[test]
fn the_payment_of_the_list_not_taken_reads_unpaid() {
    let pay = |generic| {
        let mana = gx_ir::cost::ManaCost {
            generic,
            ..Default::default()
        };
        vec![Effect::Pay(Box::new(gx_ir::pay::Pay {
            cost: gx_ir::cost::Cost {
                parts: vec![gx_ir::cost::CostPart::Mana(mana)],
            },
        }))]
    };
    let mut card = sorcery_with(Effect::ChooseOne(Box::new([pay(1), pay(2)])));
    let Some(Ability::Spell(b)) = card.abilities.first_mut() else {
        panic!("a spell");
    };
    b.effects.push(Effect::If {
        cond: gx_ir::flow::Cond::Paid(0),
        then: gain(1),
        otherwise: Vec::new(),
    });
    let zeroes = ops(&card)
        .iter()
        .filter(|i| i.op == Opcode::Load && i.args[1] == Arg::Imm(0))
        .count();
    assert_eq!(zeroes, 2, "one for the payment of each list");
}
