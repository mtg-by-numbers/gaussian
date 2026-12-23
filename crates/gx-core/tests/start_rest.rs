//! The rest of the game start (B13): starting life is set, never gained
//! (CR 103.4, 119.1); mulligan bottoms wait until every seat has kept and go
//! in APNAP order from the starting seat (CR 103.5, 101.4, 103.5c); a seat
//! that leaves skips its bottom (CR 800.4a); `start_choosing` lets the
//! winner of the random result choose who starts (CR 103.1).

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, apply, step};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, tally};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// A tape-like source: `seat` wins the random result, shuffles keep order.
struct Fixed {
    seat: u32,
}

impl ChanceSource for Fixed {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _p: Purpose, bound: u32) -> Result<u32, ChanceError> {
        Ok(self.seat % bound)
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        for (i, o) in order.iter_mut().enumerate() {
            *o = i as u16;
        }
        Ok(())
    }
}

/// A full log with room for a whole opening.
struct Log {
    ev: Box<[Event]>,
    n: usize,
}

impl Log {
    fn new() -> Self {
        Log {
            ev: vec![Event::new(K::GameSetup, 0); 4096].into_boxed_slice(),
            n: 0,
        }
    }
    fn kinds(&self) -> impl Iterator<Item = &Event> {
        self.ev.iter().take(self.n)
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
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

/// One game under test: every engine call runs armed and must not allocate.
struct Rig<'a> {
    g: Box<St>,
    d: Box<Dv>,
    log: Log,
    env: Env<'a, Fixed>,
}

impl<'a> Rig<'a> {
    fn new(src: &'a mut Fixed, x: &'a mut Scratch, seats: usize, choosing: bool) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(5));
        let mut d = Box::new(Dv::ZERO);
        let mut log = Log::new();
        let mut env = Env::new(src, &NoProgram, x);
        let decks: Vec<&[u16]> = vec![&DECK; seats];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        let armed = gx_alloc::check::arm();
        {
            let mut cx = Ctx::<Full, dyn FullLog, St, Fixed>::new(&mut g, &mut d, &mut log, &mut env);
            if choosing {
                game::start_choosing(&mut cx, &setup, game::Options::DEFAULT).unwrap();
            } else {
                game::start(&mut cx, &setup).unwrap();
            }
        }
        assert_eq!(armed.disarm(), 0);
        Rig { g, d, log, env }
    }

    fn step(&mut self) -> Decision {
        let armed = gx_alloc::check::arm();
        let o =
            step::<Full, dyn FullLog, St, Fixed>(&mut self.g, &mut self.d, &mut self.log, &mut self.env)
                .unwrap();
        assert_eq!(armed.disarm(), 0);
        self.env.stalls = 0;
        decision(o)
    }

    fn ans(&mut self, dec: &Decision, index: u16) -> Decision {
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, Fixed>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut self.env,
            dec.tag,
            index,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        decision(o)
    }

    fn leave(&mut self, mask: u8) {
        let armed = gx_alloc::check::arm();
        {
            let mut cx = Ctx::<Full, dyn FullLog, St, Fixed>::new(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut self.env,
            );
            assert!(game::leave(&mut cx, mask).unwrap());
        }
        assert_eq!(armed.disarm(), 0);
    }

    fn hand(&self, s: usize) -> usize {
        self.g.zone_slots(zone::hand(s)).len()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected a decision, got {other:?}"),
    }
}

const KEEP: u16 = 0;
const MULL: u16 = 1;

/// Answers the next mulligan decision, which must belong to `seat`.
fn mull(r: &mut Rig, dec: Decision, seat: u8, ans: u16) -> Decision {
    assert_eq!(dec.kind, DecisionKind::Mulligan, "a mulligan decision");
    assert_eq!(dec.seat, seat);
    r.ans(&dec, ans)
}

/// CR 103.4, 119.1: starting life is set by `GameSetup`; no `GainLife` row
/// and no seat's life-gained tally moves, at four seats and at two.
#[test]
fn starting_life_is_set_not_gained() {
    for seats in [4usize, 2] {
        let mut src = Fixed { seat: 0 };
        let mut x = Box::new(Scratch::ZERO);
        let mut r = Rig::new(&mut src, &mut x, seats, false);
        let first = r.step();
        assert_eq!(first.kind, DecisionKind::Mulligan);
        for s in 0..seats {
            assert_eq!(r.g.seats[s].life, 20, "{seats} seats, seat {s}");
            assert_eq!(r.g.history[s][tally::LIFE_GAINED], 0);
        }
        assert!(r.log.kinds().all(|e| e.event_kind() != Some(K::GainLife)));
    }
}

/// CR 103.5, 101.4, 103.5c: four seats, seat 3 starts; seats 3 and 0 each
/// mulligan twice (the first is free) and keep. No `Choose` is posed when
/// seat 3 keeps, before seat 0 has decided; seats 1 and 2 are never asked
/// to bottom; seat 3 bottoms first (APNAP from the starting seat), then
/// seat 0, each its own `Choose` of one card.
#[test]
fn bottoms_wait_for_every_seat_and_go_in_order_from_the_start() {
    let mut src = Fixed { seat: 3 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 4, false);
    let d = r.step();
    // Round 0: 3 and 0 mulligan, 1 and 2 keep.
    let d = mull(&mut r, d, 3, MULL);
    let d = mull(&mut r, d, 0, MULL);
    let d = mull(&mut r, d, 1, KEEP);
    let d = mull(&mut r, d, 2, KEEP);
    // Round 1: both mulligan again.
    let d = mull(&mut r, d, 3, MULL);
    let d = mull(&mut r, d, 0, MULL);
    // Round 2: seat 3 keeps; seat 0 has not decided, so nothing is bottomed.
    let d = mull(&mut r, d, 3, KEEP);
    assert_eq!(
        d.kind,
        DecisionKind::Mulligan,
        "no Choose before seat 0 keeps"
    );
    assert_eq!(d.seat, 0);
    assert_eq!(r.hand(3), 7);
    let d = mull(&mut r, d, 0, KEEP);
    // Now each bottoms one card, from the starting seat.
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 3));
    assert_eq!(r.hand(3), 7);
    let d = r.ans(&d, 0);
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    assert_eq!(r.hand(3), 6);
    assert_eq!(r.hand(0), 7);
    let d = r.ans(&d, 0);
    assert_ne!(
        d.kind,
        DecisionKind::Choose,
        "seats 1 and 2 are never asked"
    );
    assert_ne!(d.kind, DecisionKind::Mulligan);
    assert_eq!([r.hand(0), r.hand(1), r.hand(2), r.hand(3)], [6, 7, 7, 6]);
    // The mulligan bytes are clear once the bottoms are done.
    assert_eq!(r.g.frames[9], 0, "round cleared");
    assert_eq!(&r.g.frames[14..16], &[1, 0], "kept mask and cursor cleared");
    assert_eq!(&r.g.frames[16..24], &[0; 8], "bottom counts cleared");
}

/// CR 103.5, 103.5c: at two seats the first mulligan is not free. Seat 0
/// keeps after one mulligan while seat 1 has not decided: the bottom waits
/// for seat 1, then seat 0 and seat 1 each bottom one card in order.
#[test]
fn two_seats_bottom_after_both_keep() {
    let mut src = Fixed { seat: 0 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 2, false);
    let d = r.step();
    let d = mull(&mut r, d, 0, MULL);
    let d = mull(&mut r, d, 1, MULL);
    let d = mull(&mut r, d, 0, KEEP);
    assert_eq!(
        (d.kind, d.seat),
        (DecisionKind::Mulligan, 1),
        "bottom waits"
    );
    let d = mull(&mut r, d, 1, KEEP);
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    let d = r.ans(&d, 0);
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1));
    let d = r.ans(&d, 0);
    assert_ne!(d.kind, DecisionKind::Choose);
    assert_eq!([r.hand(0), r.hand(1)], [6, 6]);
}

/// CR 103.5c: at four seats a single mulligan is free: no bottom is asked.
#[test]
fn a_free_first_mulligan_bottoms_nothing() {
    let mut src = Fixed { seat: 0 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 4, false);
    let d = r.step();
    let d = mull(&mut r, d, 0, MULL);
    let d = mull(&mut r, d, 1, KEEP);
    let d = mull(&mut r, d, 2, KEEP);
    let d = mull(&mut r, d, 3, KEEP);
    let d = mull(&mut r, d, 0, KEEP);
    assert_ne!(d.kind, DecisionKind::Choose);
    assert_ne!(d.kind, DecisionKind::Mulligan);
    assert_eq!([r.hand(0), r.hand(1), r.hand(2), r.hand(3)], [7; 4]);
}

/// CR 800.4a: seat 1 concedes while seat 0 is bottoming. The game goes on,
/// and seat 1's own pending bottom is skipped.
#[test]
fn a_seat_that_leaves_while_another_bottoms_does_not_stop_the_game() {
    let mut src = Fixed { seat: 0 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 4, false);
    let d = r.step();
    let d = mull(&mut r, d, 0, MULL);
    let d = mull(&mut r, d, 1, MULL);
    let d = mull(&mut r, d, 2, KEEP);
    let d = mull(&mut r, d, 3, KEEP);
    let d = mull(&mut r, d, 0, MULL);
    let d = mull(&mut r, d, 1, MULL);
    let d = mull(&mut r, d, 0, KEEP);
    let d = mull(&mut r, d, 1, KEEP);
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    r.leave(1 << 1);
    let d = r.step();
    assert_eq!(
        (d.kind, d.seat),
        (DecisionKind::Choose, 0),
        "still bottoming"
    );
    let d = r.ans(&d, 0);
    assert_ne!(d.kind, DecisionKind::Choose, "seat 1's bottom is skipped");
    assert_ne!(d.kind, DecisionKind::Mulligan);
    assert_eq!(r.hand(0), 6);
}

/// CR 103.1: with `start_choosing` the winner of the random result chooses
/// who starts: one `Choose` listing every live seat; the answer is the
/// starting seat (`GameSetup` and the frame's `start`) and the mulligans
/// begin from it.
#[test]
fn the_winner_chooses_who_starts() {
    let mut src = Fixed { seat: 2 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 4, true);
    let d = r.step();
    assert_eq!((d.kind, d.seat, d.answerer), (DecisionKind::Choose, 2, 2));
    assert_eq!(d.count, 4, "every live seat is listed");
    assert_eq!(r.hand(0), 0, "nothing is dealt before the choice");
    assert!(r.log.kinds().all(|e| e.event_kind() != Some(K::Shuffle)));
    let d = r.ans(&d, 3);
    assert_eq!((d.kind, d.seat), (DecisionKind::Mulligan, 3));
    assert_eq!(r.g.frames[8], 3, "Game.start");
    let setup = r
        .log
        .kinds()
        .filter(|e| e.event_kind() == Some(K::GameSetup))
        .last()
        .unwrap();
    assert_eq!(setup.seat(), 3);
    assert_eq!(r.hand(0), 7);
    // The mulligans go round from the chosen seat.
    let d = mull(&mut r, d, 3, KEEP);
    assert_eq!(d.seat, 0);
}

/// CR 103.1, 800.4a: a winner that leaves while choosing is replaced by the
/// next live seat from it.
#[test]
fn a_winner_that_leaves_while_choosing_passes_the_choice_on() {
    let mut src = Fixed { seat: 2 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 4, true);
    let d = r.step();
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 2));
    r.leave(1 << 2);
    let d = r.step();
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 3));
    assert_eq!(d.count, 3, "the seat that left is not listed");
    let d = r.ans(&d, 0);
    assert_eq!((d.kind, d.seat), (DecisionKind::Mulligan, 0));
}

/// The plain entries keep today's behaviour: the random result starts.
#[test]
fn plain_start_keeps_the_random_result() {
    let mut src = Fixed { seat: 1 };
    let mut x = Box::new(Scratch::ZERO);
    let mut r = Rig::new(&mut src, &mut x, 4, false);
    let d = r.step();
    assert_eq!((d.kind, d.seat), (DecisionKind::Mulligan, 1));
}

/// CR 103.4, 119.1, 119.1c, 119.1d: `Setup.life == 0` derives starting life
/// from `Format::life(seats)`, while a nonzero value stays an explicit override.
#[test]
fn start_derives_format_life_when_zero_and_honours_override() {
    use gx_prog::format::FormatId;
    let cases = [
        (FormatId::Standard as u8, 2usize, 0u32, 20i32),
        (FormatId::Commander as u8, 4, 0, 40),
        (FormatId::Brawl as u8, 2, 0, 25),
        (FormatId::Brawl as u8, 4, 0, 30),
        (FormatId::Commander as u8, 4, 17, 17),
    ];
    for (format, seats, life, want) in cases {
        let mut src = Fixed { seat: 0 };
        let mut x = Box::new(Scratch::ZERO);
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(5));
        let mut d = Box::new(Dv::ZERO);
        let mut log = Log::new();
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let decks: Vec<&[u16]> = vec![&DECK; seats];
        let setup = Setup {
            decks: &decks,
            life,
            format,
        };
        let armed = gx_alloc::check::arm();
        let mut cx = Ctx::<Full, dyn FullLog, St, Fixed>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(&mut cx, &setup).unwrap();
        drop(armed);
        for s in 0..seats {
            assert_eq!(
                g.seats[s].life, want,
                "format {format} seats {seats} life {life}"
            );
            assert_eq!(g.history[s][tally::LIFE_GAINED], 0);
        }
    }
}
