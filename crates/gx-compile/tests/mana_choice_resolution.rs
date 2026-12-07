//! "Add one mana of any colour" outside a mana ability (a spell, a trigger,
//! an ability with a target): the type is chosen as the effect resolves
//! (CR 608.2d, 106.4), one `CHOOSE_VALUE` of one option per type, then one
//! `ADD_MANA` arm per option. On main every such card refused
//! `engine:mana choice outside an ability`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, Zone};
use gx_prog::op::{Arg, Instr, OPTION_BASE, Opcode, d02_ir_program_filters::Op};

const FIVE: [Mana; 5] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];

fn choice(identity: bool) -> Effect {
    Effect::AddManaChoice {
        colours: FIVE.to_vec(),
        amount: 2,
        identity,
    }
}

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

fn decode(ops: &[Op]) -> Vec<Instr> {
    ops.iter().filter_map(|o| Instr::decode(*o).ok()).collect()
}

/// The `ADD_MANA` constants the routine runs when the choice answers `v`:
/// a walk of its `CHOOSE_VALUE`, `EQ`, `JUMP_IF_NOT` and `JUMP` ops.
fn run(ops: &[Instr], v: u16) -> Vec<u16> {
    let (mut regs, mut pc, mut out) = ([0u16; 16], 0usize, Vec::new());
    while let Some(i) = ops.get(pc) {
        pc += 1;
        match (i.op, i.args) {
            (Opcode::ChooseValue, [Arg::Reg(d), ..]) => regs[usize::from(d)] = v,
            (Opcode::Eq, [Arg::Reg(d), Arg::Reg(a), Arg::Imm(b)]) => {
                regs[usize::from(d)] = u16::from(regs[usize::from(a)] == b);
            }
            (Opcode::JumpIfNot, [Arg::Reg(r), Arg::Imm(to), _]) if regs[usize::from(r)] == 0 => {
                pc = usize::from(to);
            }
            (Opcode::Jump, [Arg::Imm(to), ..]) => pc = usize::from(to),
            (Opcode::AddMana, [_, Arg::Const(k), _]) => out.push(k),
            (Opcode::Ret, _) => break,
            _ => {}
        }
    }
    out
}

/// A spell's choice of five colours is one five-option decision, and each
/// answer adds exactly its own colour's mana.
#[test]
fn a_spell_chooses_its_mana_type_on_resolution() {
    let row = layout::compile(&sorcery_with(choice(false)), &Subtypes::default())
        .expect("a choice on resolution compiles");
    let ops = decode(&row.ops);
    let picks: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::ChooseValue).collect();
    assert_eq!(picks.len(), 1, "{ops:?}");
    assert_eq!(picks[0].args[1], Arg::Imm(OPTION_BASE + 5));
    assert_eq!(row.adds.len(), 5);
    assert!(row.adds.iter().all(|&(_, n)| n == 2), "{:?}", row.adds);
    let ran: Vec<Vec<u16>> = (0..5).map(|v| run(&ops, v)).collect();
    assert!(ran.iter().all(|r| r.len() == 1), "one arm each: {ran:?}");
    let mut ks: Vec<u16> = ran.iter().map(|r| r[0]).collect();
    ks.dedup();
    assert_eq!(ks.len(), 5, "each answer its own arm: {ran:?}");
}

/// An ability with a target is no mana ability (CR 605.1a): it is not split
/// into one ability per colour but compiles once, choosing on resolution.
#[test]
fn a_targeted_ability_chooses_on_resolution() {
    let ab = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![choice(false)],
            ..Default::default()
        },
    };
    let c = Card {
        types: vec![CardType::Artifact],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![ab],
        ..Card::default()
    };
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    assert!(!row.abilities[0].mana);
    let ops = decode(&row.abilities[0].ops);
    assert_eq!(
        ops.iter().filter(|i| i.op == Opcode::ChooseValue).count(),
        1
    );
}

/// A choice limited to the commander's colour identity (CR 903.4f) still
/// refuses by name outside a mana ability.
#[test]
fn an_identity_choice_on_resolution_still_refuses() {
    let e = layout::compile(&sorcery_with(choice(true)), &Subtypes::default()).unwrap_err();
    assert_eq!(e, "engine:mana choice outside an ability");
}
