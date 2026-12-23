//! The two-seat layout `n2` runs a game to its end (D30; docs/hld/13-multiplayer.md
//! "Two-seat build"; CR 100.1, 103.8a, 104.2a, 704.5b): a seeded two-seat game
//! on `n2`, every decision answered with its first entry, ends when a seat
//! draws from an empty library, with no allocation. The same game on `n4`
//! (seats 2 and 3 empty) logs the same events and ends the same way: the
//! layout changes what a fork copies, never a rule.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::EmitStore;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_view::ce::part::NoProgram;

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

const DECK: [u16; 20] = [1; 20];
const SEATS: usize = 2;
const CAP: usize = 1 << 17;

/// What a game left behind: its events, the decisions answered, and whether
/// `step` reported it over.
struct Played {
    ev: Vec<Event>,
    decisions: u32,
    over: bool,
    allocs: u32,
}

macro_rules! play {
    ($fn:ident, $m:ident) => {
        /// Plays the seeded two-seat game on this layout to its end.
        fn $fn(seed: u64) -> Played {
            type St = gx_state::store::$m::Store;
            type Dv = gx_state::store::$m::Derived;
            type Sx = gx_state::scratch::$m::Scratch;
            let mut g = Box::new(St::EMPTY);
            g.set_rng(&Xoshiro256::from_seed(seed));
            let mut d = Box::new(Dv::ZERO);
            let mut x = Box::new(Sx::ZERO);
            let mut log = Box::new(Log {
                ev: Vec::with_capacity(CAP),
            });
            let decks: Vec<&[u16]> = (0..SEATS).map(|_| &DECK[..]).collect();
            let armed = gx_alloc::check::arm();
            {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &PROG, &mut *x);
                let mut cx =
                    Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut *log, &mut env);
                let setup = Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                };
                game::start(&mut cx, &setup).unwrap();
            }
            let (mut decisions, mut over) = (0u32, false);
            for _ in 0..50_000 {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &PROG, &mut *x);
                let o =
                    step::<Full, dyn FullLog, St, StoreRng>(&mut g, &mut d, &mut *log, &mut env).unwrap();
                let Outcome::Decision(dn) = o else {
                    over = matches!(o, Outcome::Over);
                    break;
                };
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &PROG, &mut *x);
                apply::<Full, dyn FullLog, St, StoreRng>(&mut g, &mut d, &mut *log, &mut env, dn.tag, 0)
                    .unwrap();
                decisions += 1;
            }
            let allocs = armed.disarm();
            assert_eq!(g.regions().header.seat_fields[0] as usize, SEATS);
            Played {
                ev: log.ev,
                decisions,
                over,
                allocs,
            }
        }
    };
}

play!(on_n2, n2);
play!(on_n4, n4);

/// The `GameOver` rows' winner masks.
fn winners(ev: &[Event]) -> Vec<u32> {
    ev.iter()
        .filter(|e| e.event_kind() == Some(K::GameOver))
        .map(|e| e.b)
        .collect()
}

/// CR 100.1, 104.2a, 704.5b: a two-seat game on `n2` plays to its end
/// without allocating, one seat winning when the other draws from an empty
/// library.
#[test]
fn two_seat_game_on_n2_plays_to_its_end() {
    for seed in 1..=4u64 {
        let p = on_n2(seed);
        assert!(p.over, "seed {seed}: the game ended");
        assert_eq!(p.allocs, 0, "seed {seed}: no allocation");
        assert!(p.ev.len() < CAP, "seed {seed}: the log kept every event");
        let w = winners(&p.ev);
        assert_eq!(w.len(), 1, "seed {seed}: one GameOver");
        assert!(
            w[0] == 1 || w[0] == 2,
            "seed {seed}: one seat won: {:#b}",
            w[0]
        );
        let turns =
            p.ev.iter()
                .filter(|e| e.event_kind() == Some(K::TurnBegin))
                .count();
        assert!(turns > 2, "seed {seed}: {turns} turns");
    }
}

/// D30: the layout changes no rule. The same seeded two-seat game on `n2`
/// and on `n4` logs the same events (kind, seat and the `a` and `b` words;
/// `c` names zone headers, whose numbers follow the layout's N), answers as
/// many decisions and has the same winner.
#[test]
fn two_seat_game_is_the_same_on_n2_and_n4() {
    for seed in 1..=4u64 {
        let (a, b) = (on_n2(seed), on_n4(seed));
        assert!(a.over && b.over, "seed {seed}");
        assert_eq!(a.decisions, b.decisions, "seed {seed}: decisions");
        assert_eq!(a.ev.len(), b.ev.len(), "seed {seed}: events");
        for (i, (x, y)) in a.ev.iter().zip(&b.ev).enumerate() {
            let same = x.event_kind() == y.event_kind()
                && x.bits_seat == y.bits_seat
                && x.a == y.a
                && x.b == y.b;
            assert!(same, "seed {seed}: event {i} differs: {x:?} against {y:?}");
        }
        assert_eq!(winners(&a.ev), winners(&b.ev), "seed {seed}");
    }
}
