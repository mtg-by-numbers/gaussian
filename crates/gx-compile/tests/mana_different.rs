//! "Two (or three) mana of different colours" (CR 106.1, 605.3b): the picks come one
//! after another, each among the colours not yet taken, so no colour repeats. Every
//! answer sequence of the compiled routine is walked here.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::CardType;
use gx_prog::op::{Arg, Instr, OPTION_BASE, Opcode, d02_ir_program_filters::Op};

fn sorcery(n: u8) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            effects: vec![Effect::AddManaDifferent(n)],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn decode(ops: &[Op]) -> Vec<Instr> {
    ops.iter().filter_map(|o| Instr::decode(*o).ok()).collect()
}

/// The colour types the routine adds when its picks answer `picks` in turn.
fn run(ops: &[Instr], consts: &dyn Fn(u16) -> u32, picks: &[u16]) -> Vec<u32> {
    let (mut regs, mut at, mut out) = ([0u32; 32], 0usize, Vec::new());
    let mut answers = picks.iter();
    let val = |regs: &[u32; 32], a: Arg| match a {
        Arg::Reg(r) => regs[usize::from(r)],
        Arg::Imm(v) => u32::from(v),
        Arg::Const(k) => consts(k),
        _ => 0,
    };
    for i in ops {
        let [d, a, b] = i.args;
        let (x, y) = (val(&regs, a), val(&regs, b));
        let dst = match d {
            Arg::Reg(r) => usize::from(r),
            _ => 0,
        };
        match i.op {
            Opcode::ChooseValue => {
                regs[dst] = u32::from(*answers.next().expect("an answer per pick"));
            }
            Opcode::Add => regs[dst] = x + y,
            Opcode::Mul => regs[dst] = x * y,
            Opcode::Min => regs[dst] = x.min(y),
            Opcode::Max => regs[dst] = x.max(y),
            Opcode::Le => regs[dst] = u32::from(x <= y),
            Opcode::AddMana => out.push((val(&regs, a) >> 8) & 0xF),
            Opcode::Ret => break,
            op => panic!("unexpected {op:?} at {at}"),
        }
        at += 1;
    }
    out
}

fn walk(n: u8) {
    let row = layout::compile(&sorcery(n), &Subtypes::default()).expect("compiles");
    let ops = decode(&row.ops);
    let adds = row.adds.len();
    let consts = |k: u16| row.words[usize::from(k) - adds];
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), usize::from(n));
    for (k, p) in picks.iter().enumerate() {
        assert_eq!(p.args[1], Arg::Imm(OPTION_BASE + 5 - k as u16));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut answers = vec![vec![]];
    for k in 0..n {
        answers = answers
            .into_iter()
            .flat_map(|a| (0..5 - u16::from(k)).map(move |v| [a.clone(), vec![v]].concat()))
            .collect();
    }
    for a in &answers {
        let mut got = run(&ops, &consts, a);
        assert_eq!(got.len(), usize::from(n), "{a:?}");
        assert!(got.iter().all(|&t| t < 5), "a colour: {a:?} {got:?}");
        got.sort_unstable();
        got.dedup();
        assert_eq!(got.len(), usize::from(n), "no colour twice: {a:?}");
        seen.insert(got);
    }
    // Every set of `n` of the five colours is reachable.
    assert_eq!(seen.len(), 10);
}

/// CR 106.1: two picks never name the same colour.
#[test]
fn two_mana_of_different_colours_never_repeat() {
    walk(2);
}

/// CR 106.1: three picks never name the same colour.
#[test]
fn three_mana_of_different_colours_never_repeat() {
    walk(3);
}

/// CR 605.1a: a mana ability poses no choice, so the tap ability refuses by name.
#[test]
fn a_tap_ability_of_it_is_no_mana_ability() {
    let c = Card {
        types: vec![CardType::Artifact],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                effects: vec![Effect::AddManaDifferent(2)],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let e = layout::compile(&c, &Subtypes::default()).unwrap_err();
    assert_eq!(e, "engine:distinct pick in a mana ability");
}
