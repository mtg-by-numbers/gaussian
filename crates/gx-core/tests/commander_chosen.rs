//! CR 903.4b: a colour a commander chooses before the game joins its colour
//! identity. `start_chosen` adds the seat's choice to the commander mark;
//! `start_with` (no choices) keeps the card's identity alone. Invented card:
//! a white 2/2 whose identity is `W`.

gx_alloc::install!();

use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_state::event::EmitStore;
use gx_state::event::emit::commander as cmdr;
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 7;
/// The card's own identity: white.
const W: u8 = 1;

/// Every card: a white 2/2.
struct Book;

impl Program for Book {
    fn face(&self, _card: u16, _face: u8) -> Face {
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn identity(&self, _card: u16) -> u8 {
        W
    }
}

static BOOK: Book = Book;

const DECK: [u16; 12] = [CARD; 12];

/// Starts a four-seat Commander game with `chosen` (one byte per seat) through
/// `start_chosen` when `chosen` is given, else through `start_with`.
fn start(chosen: Option<&[u8]>) -> St {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(9));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let decks: [&[u16]; 4] = [&DECK; 4];
    let commanders: [&[u16]; 4] = [&[CARD]; 4];
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    let mut src = StoreRng;
    let mut log = ();
    let mut env = Env::new(&mut src, &BOOK, &mut *x);
    let mut cx = Ctx::<Full, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    match chosen {
        Some(c) => commander::start_chosen(&mut cx, &setup, &commanders, c, Options::DEFAULT),
        None => commander::start_with(&mut cx, &setup, &commanders, Options::DEFAULT),
    }
    .unwrap();
    *g
}

fn identity(g: &mut St, seat: usize) -> u8 {
    cmdr::identity(&g.regions().seats[seat])
}

/// CR 903.4b: seat 0 chooses blue before the game, so its white commander's
/// identity is white and blue; a seat past the slice chose nothing, so its
/// commander's identity is the card's own.
#[test]
fn a_chosen_colour_joins_the_commanders_identity() {
    let mut g = start(Some(&[0b10]));
    let armed = gx_alloc::check::arm();
    assert_eq!(identity(&mut g, 0), W | 0b10);
    assert_eq!(identity(&mut g, 1), W);
    assert_eq!(identity(&mut g, 2), W);
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.4b: a game started with no choice marks each commander with its
/// card's identity alone.
#[test]
fn no_choice_marks_the_cards_identity_alone() {
    let mut g = start(None);
    let armed = gx_alloc::check::arm();
    for seat in 0..4 {
        assert_eq!(identity(&mut g, seat), W);
    }
    assert_eq!(armed.disarm(), 0);
}
