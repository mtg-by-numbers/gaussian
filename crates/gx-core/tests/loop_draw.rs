//! Loop detection's pieces (CR 104.4b, 733.4): the fingerprint ignores what
//! only churns (incarnations, timestamp values, the batch counter, history
//! tallies) and tells apart what a real loop would repeat (a life total, a
//! counter, a card's place in its zone, the RNG); a pass or a one-option
//! answer leaves the resolve count, any other answer clears it; resolves
//! before turns begin are not counted. Every call runs armed: no allocation.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::game::{self, Setup};
use gx_core::control::loops::{count_answer, fingerprint, on_answer, on_resolve};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, FrameKind, StoreRng, Topic};
use gx_core::legal::{class, code};
use gx_state::event::Event;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FrameTurn};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILL: u16 = 1;
const A: u16 = 2;
const B: u16 = 3;
const DECK: [u16; 30] = [FILL; 30];
const FORCED: usize = offset_of!(FrameGame, forced);
const CHOICES: usize = FrameGame::SIZE + offset_of!(FrameTurn, choices);

struct Book;

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

#[derive(Default)]
struct NoopLog;

impl FullLog for NoopLog {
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
    log: NoopLog,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut log = NoopLog;
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &Book, &mut *x);
            let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(&mut cx, &setup).unwrap();
        }
        Self { g, d, x, log }
    }

    /// Runs `f` over a context on this world.
    fn cx<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.cx(|cx| {
            let slot = (0..cx.g.slots.len())
                .find(|&i| zone::bit(&cx.g.free, i))
                .expect("free slot") as u16;
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::battlefield(4), Pos::Top),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        })
    }

    fn fp(&mut self) -> u64 {
        let armed = gx_alloc::check::arm();
        let v = fingerprint(&mut *self.g, &gx_prog::spell::tally::Clamp::MASKED);
        assert_eq!(armed.disarm(), 0, "the fingerprint must not allocate");
        v
    }

    fn forced(&mut self) -> u64 {
        self.cx(|cx| cx.read(FORCED, 2))
    }

    fn set_forced(&mut self, n: u64) {
        self.cx(|cx| cx.set(FORCED, 2, n).unwrap());
    }
}

/// The board of two permanents, `B` put in after `A` unless `swap`.
fn board(seed: u64, swap: bool) -> World {
    let mut w = World::new(seed);
    let (first, second) = if swap { (B, A) } else { (A, B) };
    let host = w.put_bf(first, 1);
    let aura = w.put_bf(second, 1);
    w.g.slots[usize::from(aura.slot)].attached = host.to_u32();
    w
}

/// The same board with every live object a new incarnation, every timestamp
/// later in the same order, the batch counter and a history tally moved on:
/// what a loop of bounces churns.
fn churned(mut w: World) -> World {
    let live: Vec<usize> = (0..w.g.slots.len())
        .filter(|&i| w.g.slots[i].zone != zone::NONE)
        .collect();
    for &i in &live {
        let s = &mut w.g.slots[i];
        s.incarnation += 5;
        s.timestamp += 100;
    }
    for &i in &live {
        let old = w.g.slots[i].attached;
        if old != 0 {
            let host = ObjRef::from_u32(old);
            let now = w.g.slots[usize::from(host.slot)].incarnation;
            w.g.slots[i].attached = ObjRef {
                slot: host.slot,
                incarnation: now,
            }
            .to_u32();
        }
    }
    w.g.header.next_ts += 100;
    w.g.header.batch_next += 7;
    w.g.history[0][3] += 9;
    w
}

#[test]
fn churn_alone_does_not_change_the_fingerprint() {
    let mut a = board(7, false);
    let mut b = churned(board(7, false));
    assert_eq!(a.fp(), b.fp());
}

#[test]
fn what_a_loop_repeats_changes_it() {
    let base = board(7, false).fp();
    let mut life = board(7, false);
    life.g.seats[0].life -= 1;
    assert_ne!(life.fp(), base, "a life total");
    let mut counter = board(7, false);
    counter.g.slots[0].counters_0 = 1 << 24 | 1;
    assert_ne!(counter.fp(), base, "a counter");
    assert_ne!(board(7, true).fp(), base, "a card's place in its zone");
    let mut rng = board(7, false);
    rng.g.header.rng[0] ^= 1;
    assert_ne!(rng.fp(), base, "the RNG state");
    assert_ne!(board(8, false).fp(), base, "another shuffle");
}

fn decision(kind: DecisionKind, count: u16) -> Decision {
    Decision {
        seat: 0,
        answerer: 0,
        kind,
        topic: Topic::Plain,
        frame: 0,
        count,
        tag: 0,
    }
}

#[test]
fn a_pass_or_a_one_option_answer_keeps_the_count_and_a_choice_clears_it() {
    let mut w = World::new(1);
    w.cx(|cx| cx.set_pc(0, game::pc::PLAYING).unwrap());
    w.set_forced(16);
    let pass = decision(DecisionKind::Priority, 3);
    w.cx(|cx| on_answer(cx, pass, code(class::PASS, 0)).unwrap());
    assert_eq!(w.forced(), 16, "a pass is no choice");
    let one = decision(DecisionKind::Choose, 1);
    w.cx(|cx| on_answer(cx, one, code(class::CHOOSE, 0)).unwrap());
    assert_eq!(w.forced(), 16, "one option is no choice");
    let two = decision(DecisionKind::Choose, 2);
    w.cx(|cx| on_answer(cx, two, code(class::CHOOSE, 1)).unwrap());
    assert_eq!(w.forced(), 0, "a yes or no clears it");
}

#[test]
fn resolves_count_only_once_turns_have_begun_and_stop_at_sixteen() {
    let mut w = World::new(1);
    w.cx(|cx| on_resolve(cx).unwrap());
    assert_eq!(w.forced(), 0, "the mulligans are no loop");
    w.cx(|cx| cx.set_pc(0, game::pc::PLAYING).unwrap());
    for _ in 0..20 {
        w.cx(|cx| on_resolve(cx).unwrap());
    }
    assert_eq!(w.forced(), 16);
}

/// A world past the mulligans with a fresh `Turn` frame above the `Game` one.
fn in_a_turn() -> World {
    let mut w = World::new(1);
    w.cx(|cx| {
        cx.set_pc(0, game::pc::PLAYING).unwrap();
        cx.push(FrameKind::Turn, 0, &[0u8; FrameTurn::SIZE - FrameHeader::SIZE])
            .unwrap();
    });
    w
}

impl World {
    fn choices(&mut self) -> u64 {
        self.cx(|cx| cx.read(CHOICES, 2))
    }
}

#[test]
fn a_real_choice_counts_in_the_turn_and_a_pass_or_one_option_does_not() {
    let mut w = in_a_turn();
    assert_eq!(w.choices(), 0, "a new turn counts from 0");
    let pass = decision(DecisionKind::Priority, 3);
    w.cx(|cx| count_answer(cx, pass, code(class::PASS, 0)).unwrap());
    assert_eq!(w.choices(), 0, "a pass is no real choice");
    let one = decision(DecisionKind::Choose, 1);
    w.cx(|cx| count_answer(cx, one, code(class::CHOOSE, 0)).unwrap());
    assert_eq!(w.choices(), 0, "one option is no real choice");
    let two = decision(DecisionKind::Choose, 2);
    w.cx(|cx| count_answer(cx, two, code(class::CHOOSE, 1)).unwrap());
    assert_eq!(w.choices(), 1);
    let cast = decision(DecisionKind::Priority, 3);
    w.cx(|cx| count_answer(cx, cast, code(class::CHOOSE, 1)).unwrap());
    assert_eq!(w.choices(), 2, "a priority answer that is no pass counts");
}

#[test]
fn the_count_saturates_and_a_new_turn_frame_starts_it_over() {
    let mut w = in_a_turn();
    w.cx(|cx| cx.set(CHOICES, 2, u64::from(u16::MAX)).unwrap());
    let two = decision(DecisionKind::Choose, 2);
    w.cx(|cx| count_answer(cx, two, code(class::CHOOSE, 0)).unwrap());
    assert_eq!(w.choices(), u64::from(u16::MAX), "saturates, never wraps");
    w.cx(|cx| {
        cx.pop().unwrap();
        cx.push(FrameKind::Turn, 0, &[0u8; FrameTurn::SIZE - FrameHeader::SIZE])
            .unwrap();
    });
    assert_eq!(w.choices(), 0);
}

#[test]
fn before_turns_begin_nothing_is_counted() {
    let mut w = World::new(1);
    let two = decision(DecisionKind::Choose, 2);
    w.cx(|cx| count_answer(cx, two, code(class::CHOOSE, 0)).unwrap());
    assert_eq!(w.choices(), 0, "no Turn frame in the mulligans");
}
