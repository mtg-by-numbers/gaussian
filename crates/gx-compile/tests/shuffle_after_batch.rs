//! Shuffling into a library inside a simultaneous batch (CR 701.24a, 701.24c,
//! 608.2c): the moves stay inside `BATCH_OPEN`..`BATCH_CLOSE` and each
//! `SHUFFLE` runs immediately after `BATCH_CLOSE`. A loop-bound library or a
//! later library read in the same batch still refuses by name.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn union_batch(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then,
        otherwise: Vec::new(),
    }
}

fn opcodes(body: &Body) -> Vec<Opcode> {
    let c = compile(body, &Subtypes::default()).expect("compiles");
    let mut ops: Vec<Opcode> = c
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect();
    while ops.last() == Some(&Opcode::Ret) {
        ops.pop();
    }
    ops
}

fn target_creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn target_own_graveyard(slot: u8) -> Target {
    Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Graveyard), slot),
        filter: Filter::AllOf(vec![
            Filter::Zone(Zone::Graveyard),
            Filter::Owner(Relation::You),
        ]),
        players: Players::All,
    }
}

/// (a) "You gain 5 life and shuffle your graveyard into your library" under a
/// simultaneous union: moves stay inside `BATCH_OPEN`..`BATCH_CLOSE`, and
/// `SHUFFLE` follows `BATCH_CLOSE`.
#[test]
fn gain_life_and_shuffle_graveyard_in_batch() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![union_batch(vec![
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(5)),
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::Any,
                },
                Destination::LibraryShuffled,
            ),
        ])],
        ..Default::default()
    };
    let ops = opcodes(&body);
    let open = ops
        .iter()
        .position(|&o| o == Opcode::BatchOpen)
        .expect("BATCH_OPEN");
    let close = ops
        .iter()
        .position(|&o| o == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    let mv = ops.iter().position(|&o| o == Opcode::Move).expect("MOVE");
    let shuf = ops
        .iter()
        .position(|&o| o == Opcode::Shuffle)
        .expect("SHUFFLE");
    assert!(open < mv && mv < close, "MOVE inside batch: {ops:?}");
    assert!(close < shuf, "SHUFFLE after BATCH_CLOSE: {ops:?}");
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::Shuffle).count(),
        1,
        "{ops:?}"
    );
}

/// (b) "Shuffle this and target creature into their owners' libraries" in a
/// simultaneous batch: both moves stay inside the batch, and one `SHUFFLE`
/// per owner follows `BATCH_CLOSE` (with a runtime equality skip when both
/// have the same owner).
#[test]
fn shuffle_source_and_target_in_batch() {
    let body = Body {
        targets: vec![target_creature()],
        effects: vec![Effect::Move(
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Permanent,
                    Filter::AnyOf(vec![
                        Filter::SameObject(ObjRef::Source),
                        Filter::SameObject(ObjRef::Target(0)),
                    ]),
                ]),
            },
            Destination::LibraryShuffled,
        )],
        ..Default::default()
    };
    let ops = opcodes(&body);
    let open = ops
        .iter()
        .position(|&o| o == Opcode::BatchOpen)
        .expect("BATCH_OPEN");
    let close = ops
        .iter()
        .position(|&o| o == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    let moves: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| **o == Opcode::Move)
        .map(|(i, _)| i)
        .collect();
    let shuffles: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| **o == Opcode::Shuffle)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(moves.len(), 2, "two moves: {ops:?}");
    assert!(
        moves.iter().all(|&m| open < m && m < close),
        "moves inside batch: {ops:?}"
    );
    assert_eq!(shuffles.len(), 2, "one shuffle per owner: {ops:?}");
    assert!(
        shuffles.iter().all(|&s| close < s),
        "shuffles after BATCH_CLOSE: {ops:?}"
    );
}

/// Two arms shuffling the same seat's zones in one batch deduplicate to one
/// `SHUFFLE` after `BATCH_CLOSE` (CR 701.24c).
#[test]
fn same_seat_shuffled_twice_in_batch_dedupes() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![union_batch(vec![
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Hand,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::Any,
                },
                Destination::LibraryShuffled,
            ),
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::Any,
                },
                Destination::LibraryShuffled,
            ),
        ])],
        ..Default::default()
    };
    let ops = opcodes(&body);
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::Shuffle).count(),
        1,
        "one SHUFFLE for You: {ops:?}"
    );
}

/// Four up-to targets from your graveyard (`Owner(You)`) in a batch fit the
/// register file and deduplicate to a single `SHUFFLE ctx.controller`.
#[test]
fn four_own_graveyard_targets_fit_and_dedupe() {
    let body = Body {
        targets: (0..4).map(target_own_graveyard).collect(),
        effects: vec![union_batch(
            (0..4)
                .map(|i| Effect::Move(ObjSet::One(ObjRef::Target(i)), Destination::LibraryShuffled))
                .collect(),
        )],
        ..Default::default()
    };
    let ops = opcodes(&body);
    let close = ops
        .iter()
        .position(|&o| o == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    let shuffles: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| **o == Opcode::Shuffle)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(shuffles.len(), 1, "one SHUFFLE: {ops:?}");
    assert!(shuffles[0] > close, "SHUFFLE after BATCH_CLOSE: {ops:?}");
}

/// (c) Loop-bound library inside a for-each-player batch refuses by name.
#[test]
fn loop_bound_shuffle_in_batch_refuses() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 1,
            seats: Seats::All,
            body: vec![Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::Bound(1))),
                    filter: Filter::Any,
                },
                Destination::LibraryShuffled,
            )],
        }))],
        ..Default::default()
    };
    assert_eq!(
        compile(&body, &Subtypes::default()).err().as_deref(),
        Some("engine:shuffle of a loop-bound library inside a batch")
    );
}

/// (d) A later library read or positional library move in the same batch
/// refuses by name.
#[test]
fn library_read_after_batched_shuffle_refuses() {
    let draw_after = Body {
        targets: Vec::new(),
        effects: vec![union_batch(vec![
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::Any,
                },
                Destination::LibraryShuffled,
            ),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ])],
        ..Default::default()
    };
    assert_eq!(
        compile(&draw_after, &Subtypes::default()).err().as_deref(),
        Some("engine:library read after a batched shuffle")
    );

    let top_after = Body {
        targets: vec![target_creature()],
        effects: vec![union_batch(vec![
            Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter: Filter::Any,
                },
                Destination::LibraryShuffled,
            ),
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::LibraryTop),
        ])],
        ..Default::default()
    };
    assert_eq!(
        compile(&top_after, &Subtypes::default()).err().as_deref(),
        Some("engine:library read after a batched shuffle")
    );

    let loop_draw_before = Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 1,
            seats: Seats::All,
            body: vec![
                Effect::Draw(PlayerSet::One(PlayerRef::Bound(1)), Value::Fixed(1)),
                Effect::Move(
                    ObjSet::Zone {
                        zone: Zone::Graveyard,
                        players: Some(PlayerSet::One(PlayerRef::You)),
                        filter: Filter::Any,
                    },
                    Destination::LibraryShuffled,
                ),
            ],
        }))],
        ..Default::default()
    };
    assert_eq!(
        compile(&loop_draw_before, &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:library read after a batched shuffle")
    );
}

/// (d) "Shuffle any number of target cards from your graveyard into your
/// library", eight targets read as one word: one batch of moves, then one
/// `SHUFFLE` after `BATCH_CLOSE`.
#[test]
fn eight_own_graveyard_targets_shuffle_once_after_the_close() {
    let body = Body {
        targets: (0..8).map(target_own_graveyard).collect(),
        effects: vec![Effect::Move(
            ObjSet::Union((0..8).map(|i| ObjSet::One(ObjRef::Target(i))).collect()),
            Destination::LibraryShuffled,
        )],
        ..Default::default()
    };
    let ops = opcodes(&body);
    let close = ops
        .iter()
        .position(|&o| o == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    let shuffles: Vec<usize> = (0..ops.len())
        .filter(|&i| ops[i] == Opcode::Shuffle)
        .collect();
    assert_eq!(shuffles.len(), 1, "one SHUFFLE: {ops:?}");
    assert!(shuffles[0] > close, "SHUFFLE after BATCH_CLOSE: {ops:?}");
}
