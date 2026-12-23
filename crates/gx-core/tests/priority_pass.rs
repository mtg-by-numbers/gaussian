//! The `Priority` and `Choose` frames: a seat that has left the game is
//! passed over and lowers the pass count (CR 117.3d, 117.4, 800.4), and an
//! APNAP choice asks each live seat in turn order from the active seat
//! (CR 101.4). docs/hld/04-control-stack.md "Algorithms", 13 "APNAP".
//! Every run is armed and allocates nothing.

gx_alloc::install!();

use gx_core::control::{Env, StoreRng};
use gx_view::derive::NoProgram;

use gx_core::control::choose;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Outcome, apply, step};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause};

type St = n4::Store;
type Dv = n4::Derived;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const DECK: [u16; 30] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30,
];

/// A `Full` log that keeps every event row (allocated before arming).
struct Log {
    ev: Box<[Event; 8192]>,
    n: usize,
}

impl Log {
    fn new() -> Self {
        Self {
            ev: Box::new([Event::ZERO; 8192]),
            n: 0,
        }
    }
    fn rows(&self) -> &[Event] {
        &self.ev[..self.n]
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.n < self.ev.len() {
            self.ev[self.n] = *ev;
            self.n += 1;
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

struct World<L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    priority: u32,
    choose: u32,
}

fn started<J: Journal, L: FullLog + 'static>(seed: u64, mut log: L) -> World<L> {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        )
        .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    World {
        g,
        d,
        x,
        log,
        priority: 0,
        choose: 0,
    }
}

impl<L: FullLog + 'static> World<L> {
    /// Answers every decision with entry 0 (keep, pass, the first card)
    /// until `stop` holds at a decision, which is returned unanswered;
    /// `hook` runs at each decision first.
    fn drive<J: Journal>(
        &mut self,
        mut stop: impl FnMut(&St, &Decision) -> bool,
        mut hook: impl FnMut(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>, &Decision),
    ) -> Decision {
        let mut o = step::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
        )
        .unwrap();
        for _ in 0..10_000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected a decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
                let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
                    &mut self.g,
                    &mut self.d,
                    &mut self.log,
                    &mut env,
                );
                hook(&mut cx, &dec);
            }
            match dec.kind {
                DecisionKind::Priority => self.priority += 1,
                DecisionKind::Choose => self.choose += 1,
                _ => {}
            }
            o = apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("no stop within the budget");
    }
}

fn emit<J: Journal>(cx: &mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>, ev: Event) -> ObjRef {
    cx.emit_with(&ev, &[]).unwrap()
}

fn turn_no(g: &St) -> u32 {
    g.turn_plan.turn_no
}

/// Per turn: (active seat, extra flag, the step ids begun in order).
fn turns(log: &[Event]) -> Vec<(u8, bool, Vec<u8>)> {
    let mut out: Vec<(u8, bool, Vec<u8>)> = Vec::new();
    for e in log {
        match e.event_kind() {
            Some(K::TurnBegin) => out.push((e.seat(), e.flags() & 1 != 0, Vec::new())),
            Some(K::StepBegin) => out.last_mut().unwrap().2.push(e.c() as u8),
            _ => {}
        }
    }
    out
}

/// Seat `left` leaves at the first priority decision: it never receives
/// priority again, and three passes end each priority step (CR 117.4,
/// 800.4: the live count falls, passes are kept).
#[test]
fn a_seat_that_left_is_skipped_and_three_passes_end_the_step() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(5, Log::new());
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let gone = (first.seat + 2) % 4;
    let from = w.log.n;
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let b = cx.batch().unwrap();
        emit(&mut cx, Event::new(K::SeatLeaves, b).with_b(1 << gone));
    }
    w.priority = 0;
    w.drive::<Full>(|g, _| turn_no(g) == 2, |_, _| {});
    assert_eq!(armed.disarm(), 0);
    let log = &w.log.rows()[from..];
    assert!(
        log.iter()
            .filter(|e| e.event_kind() == Some(K::PriorityTo))
            .all(|e| e.seat() != gone)
    );
    // Eight priority steps of three passes, in turn one.
    assert_eq!(w.priority, 8 * 3);
    let t = turns(w.log.rows());
    assert_eq!(t[1].0, (first.seat + 1) % 4);
}

/// An APNAP choice (each seat discards one card) asks the active seat
/// first, then each live seat in turn order, one pick each, and every
/// pick is delivered to the destination frame (CR 101.4, 514.1).
#[test]
fn an_apnap_choice_asks_each_live_seat_in_turn_order() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(17, Log::new());
    let mut askers = Vec::with_capacity(8);
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let from = w.log.n;
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let p = cx.frame(first.frame).unwrap();
        let step_at = p.below;
        cx.answer(first.frame, 0).unwrap();
        choose::push(
            &mut cx,
            &choose::Spec {
                kind: choose::kind::HAND,
                seat: first.seat,
                min: 1,
                max: 1,
                apnap: true,
                dest: step_at,
                reg: 0,
            },
        )
        .unwrap();
    }
    w.drive::<Full>(
        |_, d| d.kind == DecisionKind::Priority,
        |_, d| {
            assert_eq!(d.kind, DecisionKind::Choose);
            assert_eq!(d.count, 7, "seven cards, no done before the minimum");
            askers.push(d.seat);
        },
    );
    assert_eq!(armed.disarm(), 0);
    let s = first.seat;
    assert_eq!(askers, vec![s, (s + 1) % 4, (s + 2) % 4, (s + 3) % 4]);
    let discards = w.log.rows()[from..]
        .iter()
        .filter(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Discard as u8)
        .count();
    assert_eq!(discards, 4);
    for seat in 0..4 {
        assert_eq!(w.g.zone_slots(zone::hand(seat)).len(), 6);
        assert_eq!(w.g.zone_slots(zone::graveyard(seat)).len(), 1);
    }
}

/// The active seat passes, the next seat passes, then the active seat
/// leaves: its pass no longer counts, so the round does not end early and
/// the fourth seat still gets priority (CR 117.4, 800.4).
/// Its turn goes on without it: no draw in its draw step, and priority
/// starts at the next live seat (800.4j; F7).
#[test]
fn a_seat_that_passed_and_then_left_does_not_end_the_round() {
    gx_alloc::alone!();
    let _s = serial();
    let mut w = started::<Full, Log>(31, Log::new());
    let mut seen: Vec<(u8, u8)> = Vec::with_capacity(64);
    let armed = gx_alloc::check::arm();
    let first = w.drive::<Full>(|_, d| d.kind == DecisionKind::Priority, |_, _| {});
    let s = first.seat;
    let from = w.log.n;
    let mut k = 0;
    w.drive::<Full>(
        |g, _| turn_no(g) == 2,
        |cx, d| {
            if d.kind != DecisionKind::Priority {
                return;
            }
            let cursor = cx.g.regions().turn_plan.cursor;
            seen.push((cursor, d.seat));
            if k == 2 {
                let b = cx.batch().unwrap();
                emit(cx, Event::new(K::SeatLeaves, b).with_b(1 << s));
            }
            k += 1;
        },
    );
    assert_eq!(armed.disarm(), 0);
    let at = |step: u8| -> Vec<u8> {
        seen.iter()
            .filter(|(c, _)| *c == step)
            .map(|&(_, seat)| seat)
            .collect()
    };
    let n = |i: u8| (s + i) % 4;
    use gx_core::control::step::id;
    assert_eq!(
        at(id::UPKEEP),
        vec![s, n(1), n(2), n(3)],
        "the fourth seat still acts"
    );
    assert_eq!(
        at(id::DRAW),
        vec![n(1), n(2), n(3)],
        "priority starts at the next live seat"
    );
    let log = &w.log.rows()[from..];
    assert!(
        !log.iter().any(|e| e.event_kind() == Some(K::Draw)),
        "a departed active seat does not draw"
    );
    let t = turns(w.log.rows());
    assert_eq!(
        t[0].2.len(),
        10,
        "the turn runs every step without its seat"
    );
    assert_eq!(t[1].0, n(1));
}

/// `passes_after`: a departed seat lowers the counter only if it is one of
/// the `passes` seats before the holder in turn order (CR 117.4).
#[test]
fn passes_after_counts_only_departed_passers() {
    gx_alloc::alone!();
    use gx_core::control::priority::passes_after;
    // Seats 0 and 1 passed, holder 2; seat 0 leaves: one pass left.
    assert_eq!(passes_after(2, 0b1111, 0b0001, 2, 4), 1);
    // Seat 3 (not yet passed) leaves: both passes stand.
    assert_eq!(passes_after(2, 0b1111, 0b1000, 2, 4), 2);
    // The holder leaves: it had not passed.
    assert_eq!(passes_after(2, 0b1111, 0b0100, 2, 4), 2);
    // Seat 1 already gone from the round's live mask is not counted.
    assert_eq!(passes_after(2, 0b1101, 0b0001, 3, 4), 1);
    // Any seat byte, no shift overflow.
    assert_eq!(passes_after(3, 0xff, 0xff, 200, 8), 0);
}
