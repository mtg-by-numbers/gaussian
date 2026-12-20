//! An amount divided over a run word (CR 601.2d, 608.2b; #4344 design B, slice 5): the damage
//! to the word loops its picks, and each pick's share is read with `RUN_SHARE` from the loop's
//! register, so the shares of picks past the eight places are dealt. Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{layout, routine};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{
    Body, Effect, Players, Recipient, Target, TargetBase, TargetCount, TargetForm, TargetKind,
};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn spec() -> Target {
    Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

/// "12 damage divided as you choose among any number of target creatures": one place and
/// a run word, the damage on the word with the place's share.
fn body() -> Body {
    Body {
        targets: vec![spec()],
        effects: vec![Effect::Damage {
            to: Recipient::Objects(ObjSet::RunWord),
            amount: Value::Share(0),
        }],
        counts: vec![TargetCount {
            start: 0,
            places: 1,
            min_x: false,
            max_x: false,
        }],
        divided: Some(TargetForm::Divided {
            spec: spec(),
            up_to: Value::Fixed(12),
            total: Value::Fixed(12),
        }),
        ..Body::default()
    }
}

fn instrs(c: &routine::Compiled) -> Vec<Instr> {
    c.ops
        .iter()
        .filter_map(|&o| Instr::decode(o).ok())
        .collect()
}

fn sorcery(b: Body) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(b)],
        ..Default::default()
    }
}

/// CR 601.2d, 608.2b: the picks are gathered by `RUN_WORD` and looped; inside the loop
/// `RUN_SHARE` reads the share of the pick in the loop register, from entry 1.
#[test]
fn each_pick_reads_its_own_share() {
    let b = body();
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ins = instrs(&c);
    let op = |o: Opcode| ins.iter().find(|i| i.op == o).copied();
    let head = op(Opcode::ForEachIn).expect("a loop over the picks");
    let share = op(Opcode::RunShare).expect("each pick's share");
    assert!(op(Opcode::RunWord).is_some() && op(Opcode::DealDamage).is_some());
    assert!(op(Opcode::TargetShare).is_none(), "no share read at a place");
    assert_eq!(share.args[1], head.args[0], "the share of the loop's object");
    assert_eq!(share.args[2], Arg::Imm(1), "the picks start at entry 1");
    assert_eq!(routine::run_index(&b), 2);
}

/// The spell row divides the amount and names the run word (`Program::run_word`).
#[test]
fn the_row_divides_over_its_run_word() {
    let row = layout::compile(&sorcery(body()), &Subtypes::default()).expect("compiles");
    assert_eq!((row.divide, row.run_word, row.targets.len()), (12, 2, 1));
}

/// A word divided over its places keeps `TARGET_SHARE` per place and has no run word.
#[test]
fn a_word_over_places_reads_each_place_s_share() {
    let mut b = body();
    b.targets = vec![spec(), spec()];
    b.counts.clear();
    b.divided = Some(TargetForm::Divided {
        spec: spec(),
        up_to: Value::Fixed(2),
        total: Value::Fixed(3),
    });
    b.effects = (0..2)
        .map(|i| Effect::Damage {
            to: Recipient::Target(i),
            amount: Value::Share(i),
        })
        .collect();
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ins = instrs(&c);
    assert_eq!(ins.iter().filter(|i| i.op == Opcode::TargetShare).count(), 2);
    assert!(!ins.iter().any(|i| i.op == Opcode::RunShare));
    assert_eq!(routine::run_index(&b), 0);
}
