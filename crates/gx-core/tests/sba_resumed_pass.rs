//! An `Sba` batch that waited in a `Replace` frame and then emitted only
//! bookkeeping rows performed nothing (CR 704.3, 514.3a, 117.5): the same
//! count as a batch that never waited. Every engine call runs armed.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::sba::QUIET;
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
}

impl W {
    fn counters(&mut self, o: ObjRef, n: u32) {
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(gx_view::sba_cand::counter::MINUS_ONE as u32 | n << 8);
        self.em(ev);
    }
}

/// Seat 0 can't lose and drew from an empty library; seat 2's creature has
/// two -1/-1 counters under two "dies" replacements, so its move waits on a
/// choice. Returns nothing: the frame is reached by the caller.
fn setup(w: &mut W) {
    w.create(stub::NOBODY_LOSES, 0);
    w.create(stub::DIE_TO_EXILE, 2);
    w.create(stub::DIE_TO_EXILE_TOO, 2);
    let victim = w.create(BEAR, 2);
    w.counters(victim, 2);
    while let Some(i) = w.g.slots.iter().position(|x| x.zone == zone::library(1)) {
        let o = ObjRef {
            slot: i as u16,
            incarnation: w.g.slots[i].incarnation,
        };
        w.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::exile(n4::N), Pos::Top),
            Cause::Effect,
        ));
    }
    w.em(Event::draw(0, 1, 0));
}

/// Passes until the batch waits, concedes seat 2 and answers the rebuilt
/// batch's choice if it still asks one.
fn wait_and_concede(w: &mut W) -> Outcome {
    let o = w.step();
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let o = w.apply(&d, 0);
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    assert!(matches!(o, Outcome::Decision(_)), "{o:?}");
    w.concede(2);
    w.step()
}

/// CR 704.3, 117.5: the pass that waited and then emitted `SbaChecked`
/// alone performed nothing, so the `Priority` frame is marked quiet: the
/// frame write that sets `QUIET` is in the log (the loop consumes the mark
/// at once, so no decision shows it).
#[test]
fn a_resumed_pass_of_bookkeeping_leaves_priority_quiet() {
    let mut w = W::new(31);
    setup(&mut w);
    let from = w.log.n;
    let mut o = wait_and_concede(&mut w);
    for _ in 0..50 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        if w.posing(&d) == Some(FrameKind::Priority) {
            break;
        }
        o = w.apply(&d, 0);
    }
    let quiet = w.log.ev[from..w.log.n]
        .iter()
        .filter(|e| e.event_kind() == Some(K::FrameSet) && e.b == u32::from(QUIET))
        .count();
    assert_eq!(quiet, 1, "704.3: the pass did nothing");
}

/// CR 514.3a, 704.3: the same pass inside a cleanup gives no priority.
#[test]
fn a_resumed_pass_of_bookkeeping_gives_no_cleanup_priority() {
    let mut w = W::new(32);
    let o = w.step();
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let _ = d;
    // Reach the last pass of the end step, then change the board: the
    // next check is the cleanup's.
    let mut o = o;
    let mut passes = 0;
    for _ in 0..200 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        if d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == step::id::END {
            passes += 1;
            if passes == 4 {
                break;
            }
        }
        o = w.apply(&d, 0);
    }
    setup(&mut w);
    let turn = w.g.turn_plan.turn_no;
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let o = w.apply(&d, 0);
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    assert!(matches!(o, Outcome::Decision(_)), "{o:?}");
    assert_eq!(
        w.g.turn_plan.cursor,
        step::id::CLEANUP,
        "the cleanup's pass"
    );
    w.concede(2);
    let mut o = w.step();
    for _ in 0..50 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        if d.kind == DecisionKind::Priority {
            assert!(
                w.g.turn_plan.turn_no != turn || w.g.turn_plan.cursor != step::id::CLEANUP,
                "514.3a: priority in a cleanup whose pass did nothing"
            );
            return;
        }
        o = w.apply(&d, 0);
    }
    panic!("no priority");
}
