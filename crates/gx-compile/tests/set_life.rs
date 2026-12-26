//! `Effect::SetLife` compiles to `SET_LIFE` (CR 119.5): single-seat, multi-seat
//! (reading the amount once before opening the simultaneous batch, CR 608.2h),
//! and inside `ForEachPlayer` (opening `BATCH_OPEN ... BATCH_CLOSE` around
//! `FOR_EACH_SEAT` so every player reads the board before any player's life
//! total changes, CR 101.4, 608.2h).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::flow::Cond;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn player_target() -> Target {
    Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }
}

fn try_compile_spell(targets: Vec<Target>, effects: Vec<Effect>) -> Result<Vec<Instr>, String> {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets,
            effects,
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).map_err(|e| e.to_string())?;
    Ok(row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("op decodes"))
        .collect())
}

fn compile_spell(targets: Vec<Target>, effects: Vec<Effect>) -> Vec<Instr> {
    try_compile_spell(targets, effects).expect("spell compiles")
}

#[test]
fn single_target_and_target_amount_compile_to_set_life() {
    let ops = compile_spell(
        vec![player_target()],
        vec![Effect::SetLife(
            PlayerSet::One(PlayerRef::Target(0)),
            Value::Fixed(10),
        )],
    );
    let set = ops
        .iter()
        .find(|i| i.op == Opcode::SetLife)
        .expect("SET_LIFE emitted");
    assert_eq!(set.to_string(), "SET_LIFE r0, #10");

    // Target player read only inside the amount expression is still tracked.
    let ops = compile_spell(
        vec![player_target()],
        vec![Effect::SetLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::Life(PlayerRef::Target(0)))),
        )],
    );
    assert!(ops.iter().any(|i| i.op == Opcode::SetLife));
}

#[test]
fn multi_seat_reads_amount_once_before_batched_loop() {
    let ops = compile_spell(
        Vec::new(),
        vec![Effect::SetLife(
            PlayerSet::All,
            Value::Expr(Box::new(Expr::Life(PlayerRef::You))),
        )],
    );
    let get = ops
        .iter()
        .position(|i| i.op == Opcode::Get)
        .expect("GET life");
    let open = ops
        .iter()
        .position(|i| i.op == Opcode::BatchOpen)
        .expect("BATCH_OPEN");
    let loop_head = ops
        .iter()
        .position(|i| i.op == Opcode::ForEachSeat)
        .expect("FOR_EACH_SEAT");
    let set = ops
        .iter()
        .position(|i| i.op == Opcode::SetLife)
        .expect("SET_LIFE");
    let close = ops
        .iter()
        .position(|i| i.op == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    assert!(get < open && open < loop_head && loop_head < set && set < close);
}

#[test]
fn for_each_player_set_life_batches_all_seats_together() {
    let ops = compile_spell(
        Vec::new(),
        vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::SetLife(
                PlayerSet::One(PlayerRef::Bound(0)),
                Value::Expr(Box::new(Expr::LowestLife)),
            )],
        }))],
    );
    let open = ops
        .iter()
        .position(|i| i.op == Opcode::BatchOpen)
        .expect("BATCH_OPEN");
    let outer = ops
        .iter()
        .position(|i| i.op == Opcode::ForEachSeat)
        .expect("outer FOR_EACH_SEAT");
    let set = ops
        .iter()
        .position(|i| i.op == Opcode::SetLife)
        .expect("SET_LIFE");
    let close = ops
        .iter()
        .position(|i| i.op == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    assert!(open < outer && outer < set && set < close);
}

/// A batched `ForEachPlayer` refuses `Draw` or `Mill` beside another line
/// (`DRAW` needs a flush; `MILL` reads unflushed library slots) and refuses
/// `SetLife` beside another instruction that can change the same player's life
/// total inside `BATCH_OPEN`.
#[test]
fn for_each_player_batch_refuses_unsafe_draw_mill_and_double_life_change() {
    let batch = |seats, body| {
        try_compile_spell(
            Vec::new(),
            vec![Effect::ForEachPlayer(Box::new(ForEach {
                binding: 0,
                seats,
                body,
            }))],
        )
    };
    let bound = PlayerSet::One(PlayerRef::Bound(0));
    assert!(
        batch(
            Seats::All,
            vec![
                Effect::SetLife(bound, Value::Fixed(10)),
                Effect::Draw(bound, Value::Fixed(1)),
            ],
        )
        .is_err()
    );
    assert!(
        batch(
            Seats::All,
            vec![
                Effect::SetLife(bound, Value::Fixed(10)),
                Effect::Mill(bound, Value::Fixed(1)),
            ],
        )
        .is_err()
    );
    assert!(
        batch(
            Seats::All,
            vec![
                Effect::SetLife(bound, Value::Fixed(10)),
                Effect::LoseLife(bound, Value::Fixed(2)),
            ],
        )
        .is_err()
    );
    assert!(
        batch(
            Seats::All,
            vec![
                Effect::SetLife(bound, Value::Fixed(10)),
                Effect::SetLife(bound, Value::Fixed(5)),
            ],
        )
        .is_err()
    );
    // Alone it stays.
    assert!(batch(Seats::All, vec![Effect::SetLife(bound, Value::Fixed(10))]).is_ok());
}

/// The same holds for the parts of one instruction that act together, however
/// deep they stand, and for damage of every kind.
#[test]
fn a_batch_with_a_set_life_total_has_no_other_change_of_life() {
    let you = PlayerSet::One(PlayerRef::You);
    let set = |n| Effect::SetLife(you, Value::Fixed(n));
    let at_once = |then| Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then,
        otherwise: Vec::new(),
    };
    let refused = |body| try_compile_spell(Vec::new(), vec![at_once(body)]).is_err();
    assert!(refused(vec![at_once(vec![set(10)]), at_once(vec![set(5)])]));
    assert!(refused(vec![
        at_once(vec![set(10)]),
        at_once(vec![Effect::LoseLife(you, Value::Fixed(2))]),
    ]));
    assert!(!refused(vec![set(10)]));
}
