//! Seat count N from 2 to 8 and APNAP across seats (docs/hld/13-multiplayer.md
//! "Decisions" seat count, "Algorithms" APNAP; CR 101.4, 103.1, 800.1,
//! 800.4j, 800.4k, 104.2a): an eight-seat game on the `n8` layout starts,
//! takes turns in seat order, skips seats that conceded, and ends with the
//! last seat standing. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::priority::{apnap, first_live, next_live};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::EmitStore;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n8::Scratch;
use gx_state::store::n8;
use gx_view::ce::part::NoProgram;

type St = n8::Store;
type Dv = n8::Derived;

static PROG: NoProgram = NoProgram;

struct Log {
    ev: Vec<Event>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.ev.len() < self.ev.capacity() {
            self.ev.push(*ev);
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
}

const DECK: [u16; 20] = [1; 20];

impl W {
    fn new(seats: usize, seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: Vec::with_capacity(1 << 16),
            }),
        };
        let decks: Vec<&[u16]> = (0..seats).map(|_| &DECK[..]).collect();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn leave(&mut self, mask: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        game::leave(&mut cx, mask).unwrap()
    }

    /// Answers entry 0 (keep, pass, the first pick) until `turns` more
    /// `TurnBegin` rows are logged or the game ends; the active seats seen.
    fn play(&mut self, turns: usize) -> Vec<u8> {
        let mut seen = Vec::with_capacity(32);
        self.play_into(turns, &mut seen);
        seen
    }

    /// [`W::play`] into a caller's vector (no allocation within capacity).
    fn play_into(&mut self, turns: usize, seen: &mut Vec<u8>) {
        let mut o = self.step();
        for _ in 0..20_000 {
            let Outcome::Decision(d) = o else { break };
            let from = self.log.ev.len();
            o = self.apply(&d, 0);
            for e in &self.log.ev[from..] {
                if e.event_kind() == Some(K::TurnBegin) {
                    seen.push(self.g.regions().header.seat_fields[2]);
                }
            }
            if seen.len() >= turns {
                break;
            }
        }
    }
}

/// CR 101.4, 13 "APNAP": the seats from a start in turn order, minus the
/// left mask, at eight seats; the next and first live seat skip leavers.
#[test]
fn multi_apnap_at_eight_seats_skips_left_seats() {
    let live: u8 = !(1 << 2 | 1 << 5);
    let order: Vec<u8> = apnap(6, live, 8).collect();
    assert_eq!(order, [6, 7, 0, 1, 3, 4]);
    assert_eq!(next_live(1, live, 8), 3);
    assert_eq!(first_live(5, live, 8), 6);
    assert_eq!(apnap(0, 0, 8).count(), 0);
    let four: Vec<u8> = apnap(3, 0b1011, 4).collect();
    assert_eq!(four, [3, 0, 1]);
}

/// CR 800.1, 103.1, 500.7 with 800.4k: an eight-seat game takes its turns
/// in seat order from the starting seat; after seats 2 and 5 concede
/// (800.4a through `control::game::leave`), their turns never begin.
#[test]
fn multi_eight_seats_take_turns_and_skip_leavers() {
    let mut w = W::new(8, 21);
    assert_eq!(
        w.g.regions().header.seat_fields[0],
        8,
        "GameSetup seat count"
    );
    let mut first = Vec::with_capacity(32);
    let armed = gx_alloc::check::arm();
    w.play_into(1, &mut first);
    assert_eq!(armed.disarm(), 0);
    let start = first[0];
    let turns = w.play(8);
    let want: Vec<u8> = (1..=8).map(|k| (start + k) % 8).collect();
    assert_eq!(turns, want, "turn order is seat order");
    let gone = 1u8 << 2 | 1 << 5;
    let armed = gx_alloc::check::arm();
    assert!(w.leave(gone));
    assert_eq!(armed.disarm(), 0);
    let turns = w.play(12);
    assert!(
        turns.iter().all(|&s| gone & (1 << s) == 0),
        "800.4k: {turns:?}"
    );
    assert_eq!(turns.len(), 12);
    for pair in turns.windows(2) {
        assert_eq!(pair[1], next_live(pair[0], !gone, 8), "{turns:?}");
    }
}

/// CR 104.2a at eight seats: seven seats concede, the eighth wins, and
/// `step` reports the game over.
#[test]
fn multi_last_of_eight_wins() {
    let mut w = W::new(8, 22);
    w.play(1);
    for s in [0u8, 1, 2, 3, 5, 6] {
        assert!(w.leave(1 << s));
    }
    let from = w.log.ev.len();
    assert!(w.leave(1 << 7));
    let over: Vec<u32> = w.log.ev[from..]
        .iter()
        .filter(|e| e.event_kind() == Some(K::GameOver))
        .map(|e| e.b)
        .collect();
    assert_eq!(over, [1 << 4]);
    assert!(matches!(w.step(), Outcome::Over));
}

/// CR 800.1 at the low end: two and three seats start on the eight-seat
/// layout and reach a first priority decision; one seat or nine is refused.
#[test]
fn multi_two_and_three_seats_on_the_eight_seat_layout() {
    for seats in [2usize, 3] {
        let mut w = W::new(seats, 23);
        assert_eq!(w.g.regions().header.seat_fields[0] as usize, seats);
        let mut o = w.step();
        for _ in 0..100 {
            match o {
                Outcome::Decision(d) if d.kind != DecisionKind::Priority => o = w.apply(&d, 0),
                _ => break,
            }
        }
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        assert!((d.seat as usize) < seats);
    }
    for bad in [1usize, 9] {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(1));
        let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        let mut log = Log { ev: Vec::new() };
        let decks: Vec<&[u16]> = (0..bad).map(|_| &DECK[..]).collect();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let r = game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        );
        assert!(r.is_err(), "{bad} seats");
    }
}
