//! The `Priority` frame's flags byte on a quiet pass (CR 117.5, 704.3; 04
//! "Priority"): an `Sba` pass that performed nothing marks the frame
//! `QUIET`, and CR 117.5's loop then writes the flags byte once, clearing the
//! mark and setting the loop-done flag together. A trigger put on the stack
//! after a quiet pass clears the mark, so the next run checks state-based
//! actions again. Every engine call runs armed.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::sba::QUIET;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, priority, step,
};
use gx_state::event::emit::{DECISION_PENDING, frame_set};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FramePriority;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;
use gx_view::trig_index::stub as tstub;

type St = n4::Store;
type Dv = n4::Derived;

const FLAGS: usize = offset_of!(FramePriority, flags);
const BEAR: u16 = 101;

/// Invented cards: card ids below 1000 other than `BEAR` are lands; `BEAR`
/// and the stub ids are 2/2 creatures.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = if card < 1000 && card != BEAR {
            (1, 0)
        } else {
            (1 << 3, 2)
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: card as u32,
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
    ev: [Event; 8192],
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
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Outcome) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &PROG, &mut *w.x);
            let mut cx =
                Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        }
        let o = w.step();
        let o = w.until(o, |d| d.kind == DecisionKind::Priority);
        (w, o)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
            .unwrap();
        assert_eq!(armed.disarm(), 0);
        o
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        o
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(&mut self, mut o: Outcome, mut stop: impl FnMut(&Decision) -> bool) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(&d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Creates `card` through `act`, so triggers on its entry pend.
    fn act_create(&mut self, card: u16, owner: u8) {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let env = &mut *cx.env;
        act::act::<Full, dyn FullLog, St>(cx.g, cx.d, cx.log, &mut env.derive, &[ev], &[], &[]).unwrap();
    }

    /// Seat 0 can't lose and its library is empty: after each draw from it
    /// the next SBA check has a candidate (CR 704.5b) and performs nothing.
    fn quiet_board(&mut self) {
        self.create(stub::NOBODY_LOSES, 0);
        while let Some(i) = self.g.slots.iter().position(|x| x.zone == zone::library(0)) {
            let o = ObjRef {
                slot: i as u16,
                incarnation: self.g.slots[i].incarnation,
            };
            self.em(Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::exile(n4::N), Pos::Top),
                Cause::Effect,
            ));
        }
        self.drew_empty();
    }

    /// Seat 0 draws from its empty library.
    fn drew_empty(&mut self) {
        self.em(Event::draw(0, 0, 0));
    }

    fn flags(&self, frame: u16) -> u8 {
        self.g.frames[frame as usize + FLAGS]
    }

    fn rows(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n]
    }
}

/// `FrameSet` rows writing the one flags byte of the frame at `frame`.
fn flag_writes(rows: &[Event], frame: u16) -> impl Iterator<Item = &Event> {
    let c = frame_set(frame + FLAGS as u16, 1);
    rows.iter()
        .filter(move |e| e.event_kind() == Some(K::FrameSet) && e.c() == c)
}

fn pushes_of(rows: &[Event], kind: FrameKind) -> usize {
    rows.iter()
        .filter(|e| e.event_kind() == Some(K::FramePush) && e.c() & 0xff == kind as u32)
        .count()
}

/// CR 117.5, 704.3: between two priority decisions in one step, a pass
/// whose `Sba` check performed nothing writes the `Priority` frame's flags
/// byte once for the loop (clearing `QUIET` and setting the loop-done flag
/// together), after the `Sba` frame's own write of the mark.
#[test]
fn a_quiet_pass_writes_the_flags_byte_once() {
    let (mut w, o) = W::new(41);
    w.quiet_board();
    let mut o = o;
    for round in 0..2 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        assert_eq!(d.kind, DecisionKind::Priority);
        if round > 0 {
            w.drew_empty();
        }
        let from = w.log.n;
        o = w.apply(&d, 0);
        let Outcome::Decision(next) = o else {
            panic!("{o:?}")
        };
        assert_eq!(next.kind, DecisionKind::Priority, "round {round}");
        assert_eq!(next.frame, d.frame, "the same step's priority frame");
        let rows = w.rows(from);
        assert_eq!(pushes_of(rows, FrameKind::Sba), 1, "704.3: one check ran");
        let marks = flag_writes(rows, d.frame)
            .filter(|e| e.b as u8 & QUIET != 0)
            .count();
        assert_eq!(marks, 1, "the quiet pass marks the frame once");
        let loop_writes = flag_writes(rows, d.frame)
            .filter(|e| e.b as u8 & QUIET == 0)
            .count();
        assert_eq!(
            loop_writes, 1,
            "117.5: one write clears QUIET and sets LOOP_DONE"
        );
        assert_eq!(w.flags(d.frame) & QUIET, 0, "the mark is consumed");
        assert_ne!(
            w.flags(d.frame) & priority::flag::LOOP_DONE,
            0,
            "the loop ran"
        );
    }
}

/// CR 117.5, 603.3, 704.3: after a quiet pass, a pending trigger goes on the
/// stack; the mark must be clear when the `TriggerOrder` frame is pushed, so
/// the run after it checks state-based actions again (a new `Sba` frame).
#[test]
fn a_trigger_after_a_quiet_pass_clears_the_mark_before_the_next_check() {
    let (mut w, o) = W::new(43);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    w.quiet_board();
    w.create(tstub::ENTER_WATCH, 1);
    // The entering creature fires the watcher (one pending row, 603.2).
    w.act_create(BEAR, 2);
    w.g.control.flags &= !DECISION_PENDING;
    let fl = w.flags(d.frame) & !priority::flag::LOOP_DONE;
    w.g.frames[d.frame as usize + FLAGS] = fl | QUIET;
    let from = w.log.n;
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        let armed = gx_alloc::check::arm();
        let flow = priority::before_priority(&mut cx).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert!(flow.is_some(), "the trigger hook pushed its frame");
    }
    assert_eq!(
        pushes_of(w.rows(from), FrameKind::TriggerOrder),
        1,
        "603.3: the trigger goes on the stack"
    );
    assert_eq!(
        w.flags(d.frame) & QUIET,
        0,
        "704.3: the mark is clear before the next check"
    );
    let from = w.log.n;
    let o = w.step();
    let _ = w.until(o, |d| d.kind == DecisionKind::Priority);
    assert!(
        pushes_of(w.rows(from), FrameKind::Sba) >= 1,
        "117.5: the run after the trigger checks state-based actions"
    );
}
