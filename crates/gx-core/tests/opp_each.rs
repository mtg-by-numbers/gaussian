//! "Each opponent" at four seats (CR 102.2, 102.3, 800.4a): a `FOR_EACH_SEAT` over the
//! opponents set visits every seat but the controller, and none that has left the game.
//! "Each opponent loses 1 life", an invented card. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::seats;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const DRAIN: u16 = 1;
const DRAIN_ROUTINE: u16 = 7;

/// Card 1: "each opponent loses 1 life", free.
struct Book {
    ops: [Op; 6],
    n: usize,
}

impl Book {
    /// The spell whose loop over the players `set` does `body` for each, the player in r1.
    fn new(set: u16, body: &str) -> Self {
        let text = format!("FOR_EACH_SEAT r1, #{set}, #3\n{body}\nNEXT #0\nRET");
        let mut ops = [Op::ZERO; 6];
        let n = assemble(&text, &mut ops).unwrap() + 1;
        Self { ops, n }
    }
    fn drain(&self) -> Spell<'_> {
        Spell {
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            routine: DRAIN_ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == DRAIN).then(|| self.drain())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == DRAIN_ROUTINE).then(|| self.drain())
    }
}

struct NoLog;
impl FullLog for NoLog {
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// Four seats, every deck all drains; the seats in `gone` have left.
    fn new(gone: u8, book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let a = [DRAIN; 20];
        let decks: [&[u16]; 4] = [&a, &a, &a, &a];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = NoLog;
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        if gone != 0 {
            assert!(game::leave(&mut cx, gone).unwrap());
        }
        w
    }
    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap(),
        )
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut NoLog,
                &mut env,
                d.tag,
                i,
            )
            .unwrap(),
        )
    }
    fn lives(&self) -> [i32; 4] {
        core::array::from_fn(|s| self.g.seats[s].life)
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Seat 0 casts the drain and every seat passes until it has resolved; returns the
/// lives afterwards.
fn drained(gone: u8) -> [i32; 4] {
    resolved(World::new(gone, Book::new(seats::OPPONENTS, "LOSE_LIFE r1, #1")))
}

fn resolved(mut w: World) -> [i32; 4] {
    let armed = gx_alloc::check::arm();
    let mut d = w.step();
    let mut cast = false;
    for _ in 0..200 {
        if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 && !cast {
            cast = true;
            d = w.apply(&d, 1);
            continue;
        }
        if cast && w.lives() != [20; 4] {
            break;
        }
        d = w.apply(&d, 0);
    }
    assert!(cast, "seat 0 was offered the drain");
    let lives = w.lives();
    assert_eq!(armed.disarm(), 0);
    lives
}

/// CR 102.2: every seat but the controller loses the life; the controller does not.
#[test]
fn each_opponent_is_every_other_seat() {
    assert_eq!(drained(0), [20, 19, 19, 19]);
}

/// CR 800.4a: a seat that has left is no opponent; two are left to lose it.
#[test]
fn each_opponent_skips_a_departed_seat() {
    assert_eq!(drained(1 << 2), [20, 19, 20, 19]);
}

/// CR 800.4i: the loop that looks for what a player did visits a player who has left too, and still not
/// the controller: seat 0 gains 1 life for each player the loop visits.
#[test]
fn every_opponent_visits_a_departed_seat() {
    let visited = |set| resolved(World::new(1 << 2, Book::new(set, "GAIN_LIFE ctx.controller, #1")));
    assert_eq!(visited(seats::EVERY_OPPONENT)[0], 23);
    assert_eq!(visited(seats::OPPONENTS)[0], 22);
}
