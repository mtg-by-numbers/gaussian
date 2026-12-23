//! A concession that lands inside an Sba batch waiting on a replacement
//! choice (CR 704.5a, 800.4a, 104.3a): the log holds one `SeatLeaves` per
//! seat and the departure tail runs once. Every engine call runs armed.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const LEGEND: u16 = 103;

/// Invented cards: a 2/2, a legendary 2/2; the stub ids are 2/2 creatures.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let supertypes = if card == LEGEND { 1 << 1 } else { 0 };
        let (types, pt) = if card < 1000 && card != BEAR && card != LEGEND {
            (1, 0)
        } else {
            (1 << 3, 2)
        };
        Face {
            types,
            supertypes,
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
    fn new(seed: u64) -> W {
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
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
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

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// Passes until a decision of frame kind `kind` is posed.
    fn run_to_frame(&mut self, kind: FrameKind) -> Decision {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let o = self.apply(&d, 0);
        match self.until(o, |w, d| w.posing(d) == Some(kind)) {
            Outcome::Decision(d) => d,
            other => panic!("{other:?}"),
        }
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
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

    fn concede(&mut self, seat: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let armed = gx_alloc::check::arm();
        let r = game::leave(&mut cx, 1 << seat);
        assert_eq!(armed.disarm(), 0);
        assert_eq!(r, Ok(true));
    }

    fn rows(&self, from: usize, kind: K) -> Vec<Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(|e| e.event_kind() == Some(kind))
            .copied()
            .collect()
    }
}

/// Seat 3 at 0 life, and a creature of seat 1 with lethal damage under
/// both destroy replacements: its destroy waits on a choice.
fn setup(w: &mut W) {
    w.create(stub::DESTROY_TO_EXILE, 1);
    let victim = w.create(stub::DESTROY_SELF_TO_EXILE, 1);
    w.em(Event::new(K::MarkDamage, 0)
        .with_a(victim.to_u32())
        .with_c(2));
    w.em(Event::lose_life(0, 3, 20, 0));
}

/// The log since `from`: one `SeatLeaves` with seat 3, none after the
/// concession's own batch, and one departure sequence (twelve ceased cards).
fn assert_once(w: &mut W, from: usize) {
    let leaves = w.rows(from, K::SeatLeaves);
    let named = leaves.iter().filter(|e| e.b & 1 << 3 != 0).count();
    assert_eq!(named, 1, "800.4a: one SeatLeaves for seat 3: {leaves:?}");
    let cease = w
        .rows(from, K::ZoneMove)
        .iter()
        .filter(|e| e.cause == Cause::Cease as u8)
        .count();
    assert_eq!(cease, 12, "800.4a: the departure tail ran once");
    assert_eq!(w.rows(from, K::GameOver).len(), 0, "104.3a: three remain");
    assert_ne!(
        w.g.regions().header.seat_fields[4] & 1 << 3,
        0,
        "seat 3 stays out"
    );
}

/// CR 704.5a, 800.4a, 104.3a: seat 3 concedes while the Sba batch that
/// holds its `SeatLeaves` waits on a replacement choice.
#[test]
fn a_concession_in_a_waiting_batch_leaves_once() {
    let mut w = W::new(21);
    setup(&mut w);
    let from = w.log.n;
    let d = w.run_to_frame(FrameKind::Replace);
    w.concede(3);
    let o = w.step();
    let again = match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    };
    assert_eq!(w.posing(&again), Some(FrameKind::Replace));
    let _ = d;
    let o = w.apply(&again, 0);
    w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_once(&mut w, from);
}

/// CR 704.5a, 704.5j, 800.4a, 104.3a: seat 3 concedes at the legend choice,
/// before the pass proposes (the frame keeps the stale loser mask); the
/// batch then waits on a replacement choice.
#[test]
fn a_concession_before_the_pass_proposes_leaves_once() {
    let mut w = W::new(22);
    setup(&mut w);
    w.create(LEGEND, 1);
    w.create(LEGEND, 1);
    let from = w.log.n;
    let d = w.run_to_frame(FrameKind::Sba);
    assert_eq!(d.kind, DecisionKind::Choose);
    w.concede(3);
    let o = w.step();
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    let Outcome::Decision(r) = o else {
        panic!("{o:?}")
    };
    let o = w.apply(&r, 0);
    w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_once(&mut w, from);
}
