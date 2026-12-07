//! Raid compiles (M1P-5b, the condition half; CR 508.1, 508.4, 603.4): "if
//! you attacked this turn" as an intervening "if" is the trigger row's
//! `cond::ATTACKED_THIS_TURN` (value 1; its `Not`, "if you didn't", value 0)
//! and, tested again on resolution, a `GET` of `prop::ATTACKED_THIS_TURN` for
//! the controller; in a branch it is the same `GET`. The engine keeps only
//! whether the seat attacked, so any number but "at least one" or "none", and
//! another player, refuse by name.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::arith::{Expr, History};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::cond;

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

/// The attack history of `p` this turn compared with `n` by `op`.
fn raid(p: PlayerSet, op: Cmp, n: i32) -> Cond {
    Cond::Compare(
        Value::Expr(Box::new(Expr::TurnHistory(p, History::Attacked))),
        op,
        Value::Fixed(n),
    )
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

/// A card whose end-step trigger gains life only if `c` (CR 603.4).
fn trigger_row(c: Cond) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::End,
                players: you(),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Intervening(c), gain()],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

/// The `GET` of the controller's attack fact ahead of the first `RET`.
fn reads_attacked_first(ops: &[Instr]) -> bool {
    let get = ops.iter().position(|i| {
        i.op == Opcode::Get && i.args[2] == Arg::Imm(u16::from(prop::ATTACKED_THIS_TURN))
    });
    let ret = ops.iter().position(|i| i.op == Opcode::Ret);
    get.is_some() && get < ret
}

/// CR 603.4, 508.1: "if you attacked this turn" is a row condition tested when
/// the step begins, and the same test again on resolution.
#[test]
fn raid_as_an_intervening_if_is_a_row_condition() {
    let r = trigger_row(raid(you(), Cmp::Ge, 1)).expect("compiles");
    let t = &r.triggers[0];
    assert_eq!((t.cond.kind, t.cond.value), (cond::ATTACKED_THIS_TURN, 1));
    let ops: Vec<Instr> = t
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    assert!(reads_attacked_first(&ops), "{ops:?}");
}

/// "If you didn't attack this turn" is the same row test, inverted.
#[test]
fn not_raid_is_the_inverted_row_condition() {
    let r = trigger_row(Cond::Not(Box::new(raid(you(), Cmp::Ge, 1)))).expect("compiles");
    let t = &r.triggers[0];
    assert_eq!((t.cond.kind, t.cond.value), (cond::ATTACKED_THIS_TURN, 0));
    let r = trigger_row(raid(you(), Cmp::Lt, 1)).expect("compiles");
    assert_eq!(r.triggers[0].cond.value, 0);
}

/// CR 608.2h: in a spell's branch the fact is read when the branch is reached.
#[test]
fn raid_in_a_branch_reads_the_controllers_fact() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: raid(you(), Cmp::Ge, 1),
            then: vec![gain()],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("compiles");
    let get = c
        .ops
        .iter()
        .any(|o| o.is(Opcode::Get) && o.c == u16::from(prop::ATTACKED_THIS_TURN));
    assert!(get, "{:?}", c.ops);
}

/// Only "at least one" or "none" is a fact the engine keeps; another
/// player's attacks are not read.
#[test]
fn another_number_or_player_refuses_by_name() {
    let why = trigger_row(raid(you(), Cmp::Ge, 2)).expect_err("refuses");
    assert_eq!(why, "engine:m1p raid number");
    let theirs = PlayerSet::One(PlayerRef::EventSubject);
    let why = trigger_row(raid(theirs, Cmp::Ge, 1)).expect_err("refuses");
    assert_eq!(why, "engine:m1p raid player");
}
