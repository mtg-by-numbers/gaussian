//! A for-each-player loop that moves objects and then shuffles a bound
//! player's library (CR 101.4, 701.24a): the shuffle needs the batch written
//! first, so it follows `BATCH_CLOSE` and no op that needs a flush sits inside
//! an open batch.
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::Library;
use gx_ir::players::{ForEach, Seats};
use gx_prog::op::{Instr, Opcode};

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![
                Effect::Move(
                    ObjSet::Zone {
                        zone: Zone::Graveyard,
                        players: Some(PlayerSet::One(PlayerRef::Bound(0))),
                        filter: Filter::Any,
                    },
                    Destination::LibraryTop,
                ),
                Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(
                    PlayerRef::Bound(0),
                )))),
            ],
        }))],
        ..Default::default()
    }
}

fn ops(b: &Body) -> Vec<Opcode> {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    c.ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect()
}

/// "Each player moves their graveyard to their library and shuffles": the
/// moves are one batch; each seat's shuffle follows `BATCH_CLOSE`.
#[test]
fn a_bound_shuffle_follows_the_batch_close() {
    let ops = ops(&body());
    let close = ops.iter().position(|&o| o == Opcode::BatchClose).unwrap();
    let shuffles: Vec<usize> = (0..ops.len())
        .filter(|&i| ops[i] == Opcode::Shuffle)
        .collect();
    assert!(!shuffles.is_empty(), "{ops:?}");
    assert!(shuffles.iter().all(|&i| i > close), "{ops:?}");
}
