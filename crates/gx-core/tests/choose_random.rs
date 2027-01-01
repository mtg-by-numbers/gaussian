//! `CHOOSE_RANDOM dst, filter, seat` (CR 608.2c, 701.20; 03 "Randomness"):
//! a card picked at random from a seat's hand by the store's seeded
//! generator, one `Chance` row a pick, with no choice frame. The pick is the
//! generator's own draw over the passing cards in zone order, so a replay
//! and an undo give the same card; an empty hand draws nothing.

gx_alloc::install!();

use gx_compile::filter::{Subtypes, compile_regs};
use gx_core::control::StoreRng;
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_ir::filter::{Filter, Prop};
use gx_ir::value::{Cmp, Value};
use gx_log::replay::{Record, verify};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{
    EmitStore, Event, EventKind as K, Purpose, SourceFlag, emit, open_mark, rollback,
};
use gx_state::journal::{Full, FullLog, FullMark, Journal, Undo};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// `r0` gets a random card of the hand of the seat in `r1`.
const TEXT: &str = "CHOOSE_RANDOM r0, #0, r1\nRET";

struct Book;

impl Program for Book {
    /// Card `n` is a creature with power `n`.
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: card as i16,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

/// The word of the mode `SEATS`, without its mask.
const SEATS: u32 = (gx_prog::op::choose_hand::SEATS as u32) << 24;

/// The `Chance` rows the run appended (purpose, bound, value, source flag).
#[derive(Default)]
struct Rows {
    chance: [(u8, u32, u32, u8); 8],
    n: usize,
}

impl FullLog for Rows {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::Chance) {
            self.chance[self.n] = (ev.cause, ev.a, ev.b, ev.flags());
            self.n += 1;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// A two-seat store, seeded with `seed`, with the cards `powers` in seat 0's
/// hand (card id = power), in that order.
fn game(seed: u64, powers: &[u16]) -> (Box<St>, Box<Dv>, Vec<ObjRef>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 2;
    for s in 0..2 {
        g.seats[s].life = 20;
    }
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut objs = Vec::new();
    for (i, &p) in powers.iter().enumerate() {
        let ev = Event::zone_move(
            0,
            i as u32,
            pack_dest(zone::hand(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(p));
        objs.push(emit::<Full, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap());
    }
    (g, d, objs)
}

/// Runs `CHOOSE_RANDOM` over seat `seat` (dead when `None`) with filter
/// `f`; returns `r0` and whether it is dead.
fn run<J: Journal, L: FullLog>(
    g: &mut St,
    d: &mut Dv,
    log: &mut L,
    f: &gx_prog::filter::Filter,
    seat: Option<u32>,
) -> Result<(u32, bool), ExecError> {
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let mut ops = [Op::ZERO; 8];
    let n = assemble(TEXT, &mut ops).expect("assembles");
    let mut words = vec![0u32; f.words()];
    f.encode(&mut words);
    let routine = Routine {
        ops: &ops[..=n],
        consts: &words,
    };
    let (mut staged, mut payload) = ([Event::ZERO; 32], [0u16; 64]);
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&Book, &mut *x),
        },
    );
    ex.regs.r[1] = seat.unwrap_or(0);
    ex.regs.dead = if seat.is_none() { 0b10 } else { 0 };
    ex.run::<J, L, St, StoreRng>(g, d, log, &mut StoreRng, &routine, 100)?;
    Ok((ex.regs.r[0], ex.regs.dead & 1 != 0))
}

fn any() -> gx_prog::filter::Filter {
    gx_prog::filter::Filter::ANY
}

/// "With power 2 or less".
fn small() -> gx_prog::filter::Filter {
    let f = Filter::Compare(Prop::Power, Cmp::Le, Value::Fixed(2));
    compile_regs(&f, &Subtypes::default(), &[], None).expect("compiles")
}

/// The pick is the store generator's own `Pick` draw over the hand in zone
/// order, and over a sweep of seeds every card is picked about as often.
#[test]
fn the_pick_is_the_seeded_generators_draw_and_uniform() {
    let mut hits = [0u32; 4];
    for seed in 0..800 {
        let (mut g, mut d, objs) = game(seed, &[1, 2, 3, 4]);
        let (o, dead) = run::<Full, _>(&mut g, &mut d, &mut (), &any(), Some(0)).unwrap();
        assert!(!dead);
        let mut r = Rng::new(Xoshiro256::from_seed(seed));
        let want = r.chance(Purpose::Pick, 4).unwrap() as usize;
        assert_eq!(o, objs[want].to_u32(), "seed {seed}: the generator's draw");
        assert_eq!(
            r.state.to_bytes(),
            g.header.rng,
            "the store's generator advanced once"
        );
        hits[want] += 1;
    }
    for (i, &h) in hits.iter().enumerate() {
        assert!((150..=250).contains(&h), "card {i} picked {h} of 800 times");
    }
}

/// One `Chance` row: `Purpose::Pick`, bound the candidates, from the store's
/// generator; the hand is unchanged.
#[test]
fn one_chance_row_and_the_hand_stays() {
    let (mut g, mut d, objs) = game(7, &[1, 2, 3]);
    let mut rows = Rows::default();
    let (o, _) = run::<Full, _>(&mut g, &mut d, &mut rows, &any(), Some(0)).unwrap();
    assert_eq!(rows.n, 1, "one draw");
    let (purpose, bound, value, flag) = rows.chance[0];
    assert_eq!(purpose, Purpose::Pick as u8);
    assert_eq!(bound, 3);
    assert_eq!(flag, SourceFlag::Rng as u8);
    assert_eq!(o, objs[value as usize].to_u32(), "the row records the pick");
    let r = g.regions();
    let hand = zone::segment(r.order, r.zones, r.index, zone::hand(0));
    assert_eq!(hand.len(), 3, "nothing moved");
}

/// The filter narrows the candidates: only cards that pass are picked, and
/// the bound is their count.
#[test]
fn the_filter_narrows_the_candidates() {
    for seed in 0..64 {
        let (mut g, mut d, objs) = game(seed, &[1, 5, 2, 7]);
        let mut rows = Rows::default();
        let (o, _) = run::<Full, _>(&mut g, &mut d, &mut rows, &small(), Some(0)).unwrap();
        assert!(
            o == objs[0].to_u32() || o == objs[2].to_u32(),
            "power 2 or less"
        );
        assert_eq!(rows.chance[0].1, 2, "two candidates");
    }
}

/// An empty hand, or a dead seat operand (an illegal target): nothing is
/// drawn, the generator is unchanged and `dst` is dead (CR 608.2b).
#[test]
fn nothing_to_pick_draws_nothing() {
    let (mut g, mut d, _) = game(3, &[]);
    let start = g.header.rng;
    let mut rows = Rows::default();
    let (_, dead) = run::<Full, _>(&mut g, &mut d, &mut rows, &any(), Some(0)).unwrap();
    assert!(dead, "empty hand: dst dead");
    assert_eq!((rows.n, g.header.rng), (0, start), "no draw");
    let (mut g, mut d, _) = game(3, &[1, 2]);
    let (_, dead) = run::<Full, _>(&mut g, &mut d, &mut rows, &any(), None).unwrap();
    assert!(dead, "dead seat: dst dead");
    assert_eq!((rows.n, g.header.rng), (0, start), "no draw");
    // No candidate passes the filter: the same.
    let (mut g, mut d, _) = game(3, &[5, 6]);
    let (_, dead) = run::<Full, _>(&mut g, &mut d, &mut rows, &small(), Some(0)).unwrap();
    assert!(dead);
    assert_eq!((rows.n, g.header.rng), (0, start));
}

/// Undo restores the generator, and the run after it picks the same card;
/// replaying the journal reproduces the generator the pick left.
#[test]
fn undo_and_replay_give_the_same_pick() {
    let (mut g, mut d, _) = game(11, &[1, 2, 3, 4, 5]);
    let start = g.header.rng;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let (first, _) = run::<Undo, _>(&mut g, &mut d, &mut (), &any(), Some(0)).unwrap();
    let after = g.header.rng;
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(g.header.rng, start, "undo restores the generator");
    let (again, _) = run::<Full, _>(&mut g, &mut d, &mut (), &any(), Some(0)).unwrap();
    assert_eq!((again, g.header.rng), (first, after), "the same pick");

    // A fork of the store before the run picks the same card.
    let (mut g, mut d, _) = game(11, &[1, 2, 3, 4, 5]);
    let (mut fg, mut fd) = (Box::new(*g), Box::new(*d));
    let mut rec = Record::new(*g);
    let (live, _) = run::<Full, _>(&mut g, &mut d, &mut rec, &any(), Some(0)).unwrap();
    let (fork, _) = run::<Full, _>(&mut fg, &mut fd, &mut (), &any(), Some(0)).unwrap();
    assert_eq!((live, fork), (first, first), "the fork's pick");
    // The `Chance` row is on the tape; the replay refolds the log's hash.
    assert!(!rec.tape().is_empty(), "the draw is taped");
    verify(&rec, &g).expect("replay verifies");
}

/// With the mode `SEATS`, one of the seats of the mask is the generator's own draw, each
/// about as often, and no other seat (CR 608.2c).
#[test]
fn a_random_seat_is_the_seeded_draw_among_the_mask() {
    let mut hits = [0u32; 4];
    for seed in 0..900 {
        let (mut g, mut d, _) = game(seed, &[]);
        g.header.seat_fields[0] = 4;
        let mut rows = Rows::default();
        let who = Some(SEATS | 0b1101);
        let (s, dead) = run::<Full, _>(&mut g, &mut d, &mut rows, &any(), who).unwrap();
        let x = Rng::new(Xoshiro256::from_seed(seed))
            .chance(Purpose::Pick, 3)
            .unwrap();
        assert_eq!((s, dead), ([0, 2, 3][x as usize], false), "seed {seed}");
        assert_eq!((rows.n, rows.chance[0].1, rows.chance[0].2), (1, 3, x));
        hits[s as usize] += 1;
    }
    assert_eq!(hits[1], 0, "a seat outside the mask");
    for s in [0, 2, 3] {
        assert!((230..=370).contains(&hits[s]), "seat {s}: {} of 900", hits[s]);
    }
}

/// A seat that has left the game is not picked (CR 800.4a), and with nobody left nothing is
/// drawn and `dst` is dead.
#[test]
fn a_random_seat_is_one_still_in_the_game() {
    let at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    for seed in 0..64 {
        let (mut g, mut d, _) = game(seed, &[]);
        g.header.seat_fields[0] = 4;
        g.header.seat_fields[at] = 0b0100;
        let mut rows = Rows::default();
        let who = Some(SEATS | 0b1110);
        let (s, dead) = run::<Full, _>(&mut g, &mut d, &mut rows, &any(), who).unwrap();
        assert!(!dead && (s == 1 || s == 3), "seat {s} left");
        assert_eq!(rows.chance[0].1, 2, "two candidates");
    }
    let (mut g, mut d, _) = game(3, &[]);
    g.header.seat_fields[0] = 4;
    g.header.seat_fields[at] = 0b0100;
    let (start, mut rows) = (g.header.rng, Rows::default());
    let who = Some(SEATS | 0b0100);
    let (_, dead) = run::<Full, _>(&mut g, &mut d, &mut rows, &any(), who).unwrap();
    assert!(dead, "nobody left");
    assert_eq!((rows.n, g.header.rng), (0, start), "no draw");
}

/// Undo and a replay give the same random seat.
#[test]
fn undo_and_replay_give_the_same_seat() {
    let who = Some(SEATS | 0b1111);
    let (mut g, mut d, _) = game(11, &[]);
    g.header.seat_fields[0] = 4;
    let mut rec = Record::new(*g);
    let start = g.header.rng;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let first = run::<Undo, _>(&mut g, &mut d, &mut (), &any(), who).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(g.header.rng, start, "undo restores the generator");
    let again = run::<Full, _>(&mut g, &mut d, &mut rec, &any(), who).unwrap();
    assert_eq!(first, again, "the same seat");
    assert!(!rec.tape().is_empty(), "the draw is taped");
    verify(&rec, &g).expect("replay verifies");
}
