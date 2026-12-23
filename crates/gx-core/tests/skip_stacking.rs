//! Stacking multiple "skip your next X" effects per seat (CR 614.10a,
//! 500.11; issue #870). Every run is armed and allocates nothing.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::turn::skip;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;

const DECK: [u16; 30] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30,
];

struct Log {
    ev: Box<[Event; 16384]>,
    n: usize,
}

impl Log {
    fn new() -> Self {
        Self {
            ev: Box::new([Event::ZERO; 16384]),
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
}

fn started(seed: u64) -> World {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut log = Log::new();
    let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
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
    World { g, d, x, log }
}

impl World {
    fn drive(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
        )
        .unwrap();
        for _ in 0..20_000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
            o = apply::<Full, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut env,
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach stop condition");
    }

    fn emit_skips(&mut self, seat: u8, kind: u8, count: usize) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let b = cx.batch().unwrap();
        for _ in 0..count {
            cx.emit_with(
                &Event::new(K::SkipNext, b)
                    .with_seat(seat)
                    .with_c(kind as u32),
                &[],
            )
            .unwrap();
        }
    }
}

fn turns(rows: &[Event]) -> Vec<(u8, Vec<u8>)> {
    let mut out: Vec<(u8, Vec<u8>)> = Vec::new();
    for ev in rows {
        match ev.event_kind() {
            Some(K::TurnBegin) => out.push((ev.seat(), Vec::new())),
            Some(K::StepBegin) => {
                if let Some(last) = out.last_mut() {
                    last.1.push(ev.c() as u8);
                }
            }
            _ => {}
        }
    }
    out
}

/// CR 614.10a: two "skip your next draw step" effects skip two consecutive
/// draw steps of that seat, then the third runs normally.
#[test]
fn two_skip_next_draw_effects_skip_two_consecutive_draw_steps() {
    let mut w = started(17);
    let armed = gx_alloc::check::arm();
    let first = w.drive(|_, d| d.kind == DecisionKind::Priority);
    let s0 = first.seat;
    w.emit_skips(s0, skip::DRAW, 2);
    // Run until s0 has started 3 turns (turn numbers 1, 5, 9 -> stop at turn 10).
    w.drive(|g, _| g.turn_plan.turn_no == 10);
    assert_eq!(armed.disarm(), 0);

    let s0_turns: Vec<Vec<u8>> = turns(w.log.rows())
        .into_iter()
        .filter(|(seat, _)| *seat == s0)
        .map(|(_, steps)| steps)
        .collect();
    assert!(
        s0_turns.len() >= 3,
        "expected at least 3 turns for seat {s0}"
    );
    assert!(
        !s0_turns[0].contains(&id::DRAW),
        "first draw step should be skipped"
    );
    assert!(
        !s0_turns[1].contains(&id::DRAW),
        "second draw step should be skipped (CR 614.10a)"
    );
    assert!(
        s0_turns[2].contains(&id::DRAW),
        "third draw step should happen normally"
    );
    assert_eq!(w.g.turn_plan.skips[s0 as usize], 0);
}

/// CR 614.10a: two "skip your next turn" effects skip two consecutive turns
/// of that seat, then its third turn runs normally.
#[test]
fn two_skip_next_turn_effects_skip_two_consecutive_turns() {
    let mut w = started(29);
    let armed = gx_alloc::check::arm();
    let first = w.drive(|_, d| d.kind == DecisionKind::Priority);
    let s0 = first.seat;
    let s1 = (s0 + 1) % 4;
    w.emit_skips(s1, skip::TURN, 2);
    // Run 8 turns: without skips s1 takes turns 2, 6, 10. With 2 skips,
    // s1 is absent from the first 7 turns (s0, s2, s3, s0, s2, s3, s0) and
    // takes turn 8.
    w.drive(|g, _| g.turn_plan.turn_no == 9);
    assert_eq!(armed.disarm(), 0);

    let active: Vec<u8> = turns(w.log.rows()).into_iter().map(|(s, _)| s).collect();
    let s2 = (s0 + 2) % 4;
    let s3 = (s0 + 3) % 4;
    assert_eq!(
        &active[..8],
        &[s0, s2, s3, s0, s2, s3, s0, s1],
        "seat {s1} should skip two consecutive turns then take its third (CR 614.10a)"
    );
    assert_eq!(w.g.turn_plan.skips[s1 as usize], 0);
}
