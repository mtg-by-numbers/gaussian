//! A this-turn tally the fingerprint masks can change what a loop does (#618).
//! A mandatory loop bumps a tally each cycle and a card asks "three or more
//! this turn": the cycles below the threshold, and the one that reaches it,
//! are not a repeat, because the card behaves differently from there on
//! (CR 104.4b, 733.4). The program caps each tally at the largest constant it
//! compares plus one (`Program::tally_clamp`, hld 04 "Loop detection"), so
//! cycles that differ only below the cap are told apart and cycles past it
//! repeat. Every cycle runs the real detector (`loops::check`).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::game::{self, Setup};
use gx_core::control::loops::check;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_prog::spell::tally::{self, Clamp};
use gx_state::event::Event;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameGame;
use gx_state::store::n4;
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// The threshold of the card: "three or more creatures died this turn".
const N: i32 = 3;
const TALLY: usize = tally::CREATURES_DIED as usize;
const FORCED: usize = offset_of!(FrameGame, forced);
const DECK: [u16; 30] = [1; 30];

struct Book {
    clamp: Clamp,
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn tally_clamp(&self) -> &Clamp {
        &self.clamp
    }
}

#[derive(Default)]
struct NoopLog;

impl FullLog for NoopLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// The cycle at which `check` first ends the game (1-based), the tally being
/// the cycle's number, over a program with `clamp`; `None` within `cycles`.
fn first_draw(clamp: Clamp, cycles: u16) -> Option<u16> {
    let book = Book { clamp };
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(1));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut log = NoopLog;
    let mut src = StoreRng;
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(&mut cx, &setup).unwrap();
        cx.set_pc(0, game::pc::PLAYING).unwrap();
        cx.set(FORCED, 2, 16).unwrap();
    }
    for cycle in 1..=cycles {
        g.history[0][TALLY] = cycle;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        if check(&mut cx).unwrap() {
            return Some(cycle);
        }
    }
    None
}

#[test]
fn a_threshold_read_tally_is_no_repeat_until_it_passes_the_threshold() {
    let mut clamp = Clamp::MASKED;
    clamp.compares(tally::CREATURES_DIED, N);
    let draw = first_draw(clamp, 12).expect("a tally past every threshold repeats: a draw");
    // Cycle N is the one where the threshold turns; the state repeats only
    // once the tally is past the cap (N + 1) at three cycles in a row.
    assert!(
        draw > N as u16,
        "drawn at cycle {draw}, before the tally passed {N}"
    );
    assert_eq!(draw, N as u16 + 3, "N + 1, then two repeats of the cap");
}

#[test]
fn a_tally_no_card_compares_stays_masked() {
    assert_eq!(first_draw(Clamp::MASKED, 12), Some(3), "three equal states");
}
