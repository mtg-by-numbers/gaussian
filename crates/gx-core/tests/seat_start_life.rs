//! The seat's starting life total is recorded where a card can read it
//! (CR 103.4, 119.1, 119.1c, 119.1d, 903.7; D-ARCH1 row 4): `start` writes the
//! number it gave `GameSetup` into the seat facts record's `start_life` byte
//! (offset 9), for every seat, so a card can tell "7" from "7 more than you
//! started with". The fact is read as a byte of the record, not through a
//! field, so this file also compiles against a tree whose facts registry does
//! not name it.
//!
//! Design: docs/hld/01-store-identity-zones.md ("Facts word and seat facts").

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StepError, StoreRng};
use gx_state::facts::seat_facts_to_bytes;
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// The Commander row of `gx_prog::format::FORMATS` (CR 903.7: 40 life).
const COMMANDER: u8 = 0;
/// The seat facts record's `start_life` byte (layouts/01-seat-facts.toml).
const START_LIFE: usize = 9;

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// One store, started or refused; the log keeps nothing (`FullLog for ()`).
struct Rig<'a> {
    g: Box<St>,
    d: Box<Dv>,
    env: Env<'a, StoreRng>,
}

impl<'a> Rig<'a> {
    fn new(src: &'a mut StoreRng, x: &'a mut Scratch) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(1203));
        Rig {
            g,
            d: Box::new(Dv::ZERO),
            env: Env::new(src, &NoProgram, x),
        }
    }

    /// `start` at `seats` seats with the setup's life and format row.
    fn start(&mut self, seats: usize, life: u32, format: u8) -> Result<(), StepError> {
        let decks: Vec<&[u16]> = vec![&DECK; seats];
        let setup = Setup {
            decks: &decks,
            life,
            format,
        };
        let mut j = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut j, &mut self.env);
        let armed = gx_alloc::check::arm();
        let r = game::start(&mut cx, &setup);
        assert_eq!(armed.disarm(), 0);
        r
    }

    /// The seat facts record of `seat`, as the bytes a journal row and the
    /// wire form hold.
    fn record(&self, seat: usize) -> [u8; 16] {
        seat_facts_to_bytes(&self.g.seat_facts[seat])
    }
}

/// CR 103.4, 903.7: four seats in the Commander row start at 40, and every
/// seat's record holds that number.
#[test]
fn a_four_seat_commander_game_records_forty() {
    let mut src = StoreRng;
    let mut x = Scratch::ZERO;
    let mut r = Rig::new(&mut src, &mut x);
    r.start(4, 0, COMMANDER).unwrap();
    for s in 0..4 {
        assert_eq!(r.record(s)[START_LIFE], 40, "seat {s} starting life");
    }
}

/// CR 119.1d: the format row's two-seat column is the number a two-seat game
/// records; Brawl's is 25, its multiplayer column 30, so the two are told
/// apart.
#[test]
fn a_two_seat_game_records_the_rows_two_seat_life() {
    let mut src = StoreRng;
    let mut x = Scratch::ZERO;
    let mut r = Rig::new(&mut src, &mut x);
    r.start(2, 0, 1).unwrap();
    assert_eq!(r.record(0)[START_LIFE], 25, "seat 0 starting life");
    assert_eq!(r.record(1)[START_LIFE], 25, "seat 1 starting life");
}

/// CR 103.4, 119.1: an explicit override is the number recorded, not the
/// format row's 40.
#[test]
fn an_explicit_override_is_recorded_not_the_format_number() {
    let mut src = StoreRng;
    let mut x = Scratch::ZERO;
    let mut r = Rig::new(&mut src, &mut x);
    r.start(4, 30, COMMANDER).unwrap();
    for s in 0..4 {
        assert_eq!(r.record(s)[START_LIFE], 30, "seat {s} starting life");
    }
}

/// CR 103.4: the fact is one byte, so a setup no format row produces is
/// refused before anything is written.
#[test]
fn a_starting_life_past_one_byte_is_refused_with_nothing_written() {
    let mut src = StoreRng;
    let mut x = Scratch::ZERO;
    let mut r = Rig::new(&mut src, &mut x);
    assert_eq!(r.start(4, 300, COMMANDER), Err(StepError::BadSetup));
    assert_eq!(r.g.header.seat_fields[0], 0, "no seat count written");
    assert_eq!(r.g.control.depth, 0, "no frame pushed");
    for s in 0..4 {
        assert_eq!(r.record(s)[START_LIFE], 0, "seat {s} facts untouched");
    }
}
