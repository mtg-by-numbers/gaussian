//! `StoreRng` draws from the generator held in the store (03 "Randomness"):
//! a shuffle, a coin and a die advance the header's generator, and replaying
//! the journal from the start reproduces the same library order, with no
//! seed and no side door.

gx_alloc::install!();

use gx_core::control::StoreRng;
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_log::replay::{Record, verify};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{EmitStore, Event, Purpose, emit};
use gx_state::journal::Full;
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

const TEXT: &str = "SHUFFLE ctx.controller\nFLIP r0, ctx.controller\nROLL r1, #20, ctx.controller\nSHUFFLE ctx.controller\nRET";

/// A two-seat store with `n` cards in seat 0's library and a seeded generator.
fn game(n: usize, seed: Option<u64>) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 2;
    for s in 0..2 {
        g.seats[s].life = 20;
    }
    if let Some(seed) = seed {
        g.set_rng(&Xoshiro256::from_seed(seed));
    }
    let mut d = Box::new(Dv::ZERO);
    for i in 0..n {
        let ev = Event::zone_move(
            0,
            i as u32,
            pack_dest(zone::library(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(7 + i as u32);
        emit::<Full, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    (g, d)
}

fn run(g: &mut St, d: &mut Dv, rec: &mut Record<St>) -> Result<(), ExecError> {
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let mut ops = [Op::ZERO; 32];
    let n = assemble(TEXT, &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 64];
    let mut payload = [0u16; 128];
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *x),
        },
    );
    ex.run::<Full, Record<St>, St, StoreRng>(g, d, rec, &mut StoreRng, &routine, 1000)
        .map(|_| ())
}

fn order(g: &mut St) -> Vec<u16> {
    let slots: Vec<u16> = {
        let r = g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(0)).to_vec()
    };
    slots
        .iter()
        .map(|&s| g.slots[usize::from(s)].card)
        .collect()
}

/// A shuffle, a coin and a die through `StoreRng` advance the store's
/// generator, and the draws are the store generator's own.
#[test]
fn a_draw_through_store_rng_advances_the_store_generator() {
    let (mut g, mut d) = game(12, Some(5));
    let start = g.header.rng;
    let before = order(&mut g);
    let mut rec = Record::new(*g);
    run(&mut g, &mut d, &mut rec).unwrap();
    assert_ne!(g.header.rng, start, "the store generator advanced");
    assert_ne!(order(&mut g), before, "the library was shuffled");
    // The same four draws from a standalone copy of the seed end in the
    // same generator state.
    let mut r = Rng::new(Xoshiro256::from_seed(5));
    let mut perm = [0u16; 12];
    r.shuffle(&mut perm).unwrap();
    r.chance(Purpose::Coin, 2).unwrap();
    r.chance(Purpose::Die, 20).unwrap();
    r.shuffle(&mut perm).unwrap();
    assert_eq!(r.state.to_bytes(), g.header.rng, "the store's own stream");
}

/// Replaying the journal from the start reproduces the same library order.
#[test]
fn replaying_the_journal_reproduces_the_library_order() {
    let (mut g, mut d) = game(12, Some(9));
    let mut rec = Record::new(*g);
    run(&mut g, &mut d, &mut rec).unwrap();
    let live = order(&mut g);
    let rep = verify(&rec, &g).expect("replay verifies");
    let mut st = rep.store;
    assert_eq!(order(&mut st), live, "the replayed order is the live one");
}

/// Two runs from the same stored generator agree; a store with no generator
/// refuses the draw instead of reaching for ambient randomness.
#[test]
fn the_draw_is_a_function_of_the_store_alone() {
    let (mut a, mut da) = game(12, Some(3));
    let (mut b, mut db) = game(12, Some(3));
    let (mut ra, mut rb) = (Record::new(*a), Record::new(*b));
    run(&mut a, &mut da, &mut ra).unwrap();
    run(&mut b, &mut db, &mut rb).unwrap();
    assert_eq!(order(&mut a), order(&mut b));
    assert_eq!(a.header.rng, b.header.rng);
    let (mut u, mut du) = game(12, None);
    let mut ru = Record::new(*u);
    assert_eq!(run(&mut u, &mut du, &mut ru), Err(ExecError::Unseeded(0)));
}
