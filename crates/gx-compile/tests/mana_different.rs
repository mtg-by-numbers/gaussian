//! "Two (or three) mana of different colours" (CR 106.1, 605.3b): the colours are
//! picked lowest first, each above the last, so no colour repeats, in a spell and in
//! a mana ability alike. Every answer sequence of the compiled routine is walked here.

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

fn tap_artifact(n: u8) -> Card {
    Card {
        types: vec![CardType::Artifact],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                effects: vec![Effect::AddManaDifferent(n)],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn decode(ops: &[Op]) -> Vec<Instr> {
    ops.iter().filter_map(|o| Instr::decode(*o).ok()).collect()
}

/// The colour types the routine adds when its picks answer `picks` in turn, or
/// `None` when an answer is past its pick's options or the picks and answers
/// differ in number.
fn run(ops: &[Instr], consts: &dyn Fn(u16) -> u32, picks: &[u16]) -> Option<Vec<u32>> {
    let (mut regs, mut at, mut out) = ([0u32; 32], 0usize, Vec::new());
    let mut answers = picks.iter();
    let val = |regs: &[u32; 32], a: Arg| match a {
        Arg::Reg(r) => regs[usize::from(r)],
        Arg::Imm(v) => u32::from(v),
        Arg::Const(k) => consts(k),
        _ => 0,
    };
    while let Some(i) = ops.get(at) {
        let [d, a, b] = i.args;
        let (x, y) = (val(&regs, a), val(&regs, b));
        let dst = match d {
            Arg::Reg(r) => usize::from(r),
            _ => 0,
        };
        at += 1;
        match i.op {
            Opcode::ChooseValue => {
                let options = x - u32::from(OPTION_BASE);
                assert!((2..=8).contains(&options), "a pick of {options}");
                let v = u32::from(*answers.next()?);
                if v >= options {
                    return None;
                }
                regs[dst] = v;
            }
            Opcode::Eq => regs[dst] = u32::from(x == y),
            Opcode::JumpIfNot if regs[dst] == 0 => at = x as usize,
            Opcode::JumpIfNot => {}
            Opcode::Jump => at = val(&regs, d) as usize,
            Opcode::AddMana => out.push((x >> 8) & 0xF),
            Opcode::Ret => break,
            op => panic!("unexpected {op:?} at {at}"),
        }
    }
    answers.next().is_none().then_some(out)
}

fn walk(c: &Card, n: u8) {
    let row = layout::compile(c, &Subtypes::default()).expect("compiles");
    let (ops, adds, words) = match c.types[0] {
        CardType::Sorcery => (row.ops, row.adds, row.words),
        _ => {
            let ab = &row.abilities[0];
            (ab.ops.clone(), ab.adds.clone(), ab.words.clone())
        }
    };
    let ops = decode(&ops);
    let consts = |k: u16| words[usize::from(k) - adds.len()];
    // Every answer sequence of up to three picks of up to four options.
    let mut answers: Vec<Vec<u16>> = vec![vec![]];
    for _ in 0..3 {
        let next: Vec<Vec<u16>> = answers
            .iter()
            .filter(|a| a.len() == answers.last().map_or(0, Vec::len))
            .flat_map(|a| (0..4).map(move |v| [a.clone(), vec![v]].concat()))
            .collect();
        answers.extend(next);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut runs = 0;
    for a in &answers {
        let Some(mut got) = run(&ops, &consts, a) else {
            continue;
        };
        runs += 1;
        assert_eq!(got.len(), usize::from(n), "{a:?}");
        assert!(got.iter().all(|&t| t < 5), "a colour: {a:?} {got:?}");
        got.sort_unstable();
        got.dedup();
        assert_eq!(got.len(), usize::from(n), "no colour twice: {a:?}");
        seen.insert(got);
    }
    // Every set of `n` of the five colours is one answer sequence.
    assert_eq!((runs, seen.len()), (10, 10));
}

/// CR 106.1: two units never name the same colour.
#[test]
fn two_mana_of_different_colours_never_repeat() {
    walk(&sorcery(2), 2);
}

/// CR 106.1: three units never name the same colour.
#[test]
fn three_mana_of_different_colours_never_repeat() {
    walk(&sorcery(3), 3);
}

/// CR 605.1a, 605.3b: the tap ability is a mana ability (no register kept past
/// a pick), and it too never repeats a colour.
#[test]
fn a_tap_ability_of_it_is_a_mana_ability() {
    let c = tap_artifact(2);
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1, "one ability row");
    assert!(row.abilities[0].mana, "a mana ability");
    walk(&c, 2);
}

/// The wrong compile the scenario kills: every unit is the set's first colour.
#[test]
fn the_wrong_compile_repeats_a_colour() {
    let row = gx_compile::toggle::with(Some("different-colours-may-repeat"), || {
        layout::compile(&tap_artifact(2), &Subtypes::default()).expect("compiles")
    });
    let ab = &row.abilities[0];
    let ops = decode(&ab.ops);
    let consts = |k: u16| ab.words[usize::from(k) - ab.adds.len()];
    assert_eq!(run(&ops, &consts, &[0, 0]), Some(vec![0, 0]));
}

/// "{1}, {T}: add two mana of different colours; spend it only on planeswalker
/// spells" (CR 106.1, 106.6, 605.1a).
fn walker_land() -> Card {
    use gx_ir::cost::ManaCost;
    use gx_ir::effect::Mana;
    use gx_ir::mana::{ManaMore, Use};
    Card {
        types: vec![CardType::Land],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        generic: 1,
                        ..ManaCost::default()
                    }),
                    CostPart::Tap,
                ],
            },
            limits: Limits::default(),
            body: Body {
                effects: vec![Effect::AddManaDifferentMore(Box::new(ManaMore {
                    mana: vec![(Mana::Any, 1); 2],
                    spell: Use::Planeswalker,
                    ability: Use::None,
                    spell_subtype: None,
                    ability_subtype: None,
                    ability_any_zone: false,
                    prohibition: false,
                    of_chosen: None,
                    spell_prop: None,
                }))],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 106.6, 605.1a: the restricted form is a mana ability too, each of its
/// words carries the planeswalker-spell class, and it never repeats a colour.
#[test]
fn restricted_different_colours_carry_their_class() {
    use gx_ir::mana::Use;
    let c = walker_land();
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    let ab = &row.abilities[0];
    assert!(ab.mana, "a mana ability");
    let class = u32::from(Use::Planeswalker.code() << 3 | Use::None.code());
    assert_eq!(ab.words.len(), 5);
    assert!(ab.words.iter().all(|w| w & 0xff == class), "{:x?}", ab.words);
    walk(&c, 2);
}
