//! CR 800.4m: a departed seat's "until your next turn" records and shield rows
//! last until that seat's turn would have begun: the `Game` frame's next turn
//! choice passes over the seat (its queued extra turn at the head of the
//! queue, or its place in the normal turn order), and
//! `leave::end_skipped_turns` ends them there. They do not end at the
//! departure and do not outlast the passed-over turn. The records and rows are
//! written straight into the store; the scenario corpus plays the rule through
//! a whole game.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::leave::end_skipped_turns;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words, shield_dur};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::n4;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

/// An invented blank card set.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

struct Log {
    ev: Box<[Event; 8192]>,
    n: usize,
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    fn new() -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                ev: Box::new([Event::ZERO; 8192]),
                n: 0,
            },
        };
        w.g.set_rng(&Xoshiro256::from_seed(800));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap()
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    /// Seat `s` has left the game (the header's left mask).
    fn depart(&mut self, s: u8) {
        self.g.header.seat_fields[4] |= 1 << s;
    }

    /// A live `ce` record of duration `kind` controlled by `ctl`.
    fn record(&mut self, kind: u8, ctl: u8) -> usize {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("free ce record");
        let mut r = CeRecord {
            dur_kind: kind,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(
                &Event::new(K::CeAdd, b).with_a(0).with_c(k as u32),
                &payload,
            )
            .unwrap();
        });
        k
    }

    fn record_live(&self, k: usize) -> bool {
        self.g.ce_free[k / 32] & (1 << (k % 32)) == 0
    }

    /// A live shield row with a duration code and a controller nibble.
    fn shield(&mut self, k: usize, expires: u8, controller: u8) {
        let mut sh = Shield {
            remaining: 3,
            ..Shield::ZERO
        };
        sh.set_expires(expires);
        sh.set_controller(controller);
        self.g.shields[k] = sh;
        self.g.shields_free[k / 32] &= !(1 << (k % 32));
    }

    fn shield_live(&self, k: usize) -> bool {
        self.g.shields_free[k / 32] & (1 << (k % 32)) == 0
    }

    /// Queues an extra turn for `s` at the head of the queue.
    fn extra(&mut self, s: u8) {
        let p = &mut self.g.turn_plan;
        let n = p.n_extra();
        p.extra_turns.copy_within(0..14, 2);
        p.extra_turns[0] = s;
        p.extra_turns[1] = 0;
        p.set_n_extra(n + 1);
    }

    /// One turn choice that passes over the seats after `last`.
    fn choose(&mut self, last: u8) -> bool {
        self.with(|cx| {
            let f = cx.top().expect("a frame").at;
            end_skipped_turns(cx, f, last, false).unwrap()
        })
    }
}

/// CR 800.4m: a departed non-active seat's record survives turn choices that
/// do not pass its seat and ends at the first that does.
#[test]
fn a_departed_seats_record_ends_where_its_turn_is_passed_over() {
    let mut w = W::new();
    let k = w.record(dur::UNTIL_YOUR_NEXT_TURN, 2);
    w.depart(2);
    let n = w.log.n;
    // The choice after seat 3's turn picks seat 0, then seat 1's picks 2's
    // successor: neither passes seat 2.
    assert!(!w.choose(3));
    assert!(!w.choose(0));
    assert_eq!(w.log.n, n, "no event staged");
    assert!(w.record_live(k), "the record outlasts the departure");
    // The choice after seat 1's turn passes seat 2.
    assert!(!w.choose(1));
    assert!(!w.record_live(k), "ended where its turn would have begun");
}

/// CR 800.4m: the same for a shield row of "until your next turn".
#[test]
fn a_departed_seats_shield_row_ends_where_its_turn_is_passed_over() {
    let mut w = W::new();
    w.shield(0, shield_dur::UNTIL_YOUR_NEXT_TURN, 2);
    w.shield(1, shield_dur::STATIC, 2);
    w.depart(2);
    w.choose(3);
    assert!(w.shield_live(0), "not passed over yet");
    w.choose(1);
    assert!(!w.shield_live(0), "the row ended");
    assert!(w.shield_live(1), "a static row has no turn to end at");
}

/// CR 800.4m, 800.4j: a departed seat with a queued extra turn at the head of
/// the queue: its record ends at that choice, whichever seat took the last
/// normal turn.
#[test]
fn a_departed_seats_queued_extra_turn_ends_its_record() {
    let mut w = W::new();
    let k = w.record(dur::UNTIL_YOUR_NEXT_TURN, 2);
    w.depart(2);
    w.extra(2);
    assert!(!w.choose(3));
    assert!(!w.record_live(k));
}

/// CR 800.4m: a live seat's extra turn at the head means the next turn is
/// that seat's: the normal order passes nobody over.
#[test]
fn a_live_extra_turn_passes_over_no_seat() {
    let mut w = W::new();
    let k = w.record(dur::UNTIL_YOUR_NEXT_TURN, 2);
    w.depart(2);
    w.extra(0);
    w.choose(1);
    assert!(w.record_live(k));
}

/// No seat departed: nothing is staged and nothing ends.
#[test]
fn with_no_seat_departed_nothing_is_staged() {
    let mut w = W::new();
    let k = w.record(dur::UNTIL_YOUR_NEXT_TURN, 2);
    let n = w.log.n;
    for last in 0..4 {
        assert!(!w.choose(last));
    }
    assert_eq!(w.log.n, n, "the journal is unchanged");
    assert!(w.record_live(k));
}

/// A live seat's record is untouched by another seat's skip.
#[test]
fn a_live_seats_record_is_untouched_by_another_seats_skip() {
    let mut w = W::new();
    let live = w.record(dur::UNTIL_YOUR_NEXT_TURN, 3);
    let gone = w.record(dur::UNTIL_YOUR_NEXT_TURN, 2);
    w.depart(2);
    w.choose(1);
    assert!(!w.record_live(gone));
    assert!(w.record_live(live));
}
