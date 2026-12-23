//! A "can't lose" entry keeps its seats out of the `Sba` pass's loss
//! candidates (CR 104.3a, 704.3, 704.5a): a seat at 0 life under such a
//! permanent costs no frame and no row, while the object checks of the same
//! pass still run. Every engine call runs armed.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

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

    fn lose_life(&mut self, seat: u8, n: u32) {
        self.em(Event::lose_life(0, seat, n, 0));
    }

    fn move_to(&mut self, o: ObjRef, to: u8) {
        self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
    }

    fn live(&mut self, seat: u8) -> bool {
        self.g.regions().header.seat_fields[4] & 1 << seat == 0
    }

    fn rows(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(8192)]
    }

    fn concede(&mut self, seat: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let armed = gx_alloc::check::arm();
        let r = game::leave(&mut cx, 1 << seat);
        assert_eq!(armed.disarm(), 0);
        r.unwrap()
    }
}

fn sba_pushes(rows: &[Event]) -> usize {
    rows.iter()
        .filter(|e| e.event_kind() == Some(K::FramePush) && e.c() & 0xff == FrameKind::Sba as u32)
        .count()
}

/// Twelve `Priority` passes, returning (rows written, `Sba` frames pushed).
fn twelve_passes(seed: u64, zero_life: bool) -> (usize, usize) {
    let (mut w, o) = W::new(seed);
    w.create(stub::NOBODY_LOSES, 0);
    if zero_life {
        w.lose_life(2, 20);
    }
    let mut o = o;
    let from = w.log.n;
    for i in 0..12 {
        let Outcome::Decision(d) = o else {
            panic!("pass {i}: {o:?}")
        };
        assert_eq!(d.kind, DecisionKind::Priority, "pass {i}");
        o = w.apply(&d, 0);
    }
    let rows = w.rows(from);
    (rows.len(), sba_pushes(rows))
}

/// CR 104.3a, 704.3, 704.5a: a seat at 0 life under "players can't lose the
/// game" is not a loss candidate, so twelve passes cost exactly what they
/// cost with no seat at 0 life: no `Sba` frame, no row.
#[test]
fn a_cant_lose_seat_at_zero_life_costs_no_pass() {
    let (base_rows, base_pushes) = twelve_passes(61, false);
    let (blocked_rows, blocked_pushes) = twelve_passes(61, true);
    assert_eq!(base_pushes, 0, "no loss candidate in the baseline");
    assert_eq!(
        blocked_pushes, 0,
        "704.3: the blocked loss pushes no Sba frame"
    );
    assert_eq!(
        blocked_rows, base_rows,
        "the blocked passes write exactly the baseline's rows"
    );
}

/// CR 104.3a, 704.3: once the permanent leaves the battlefield the seat at
/// 0 life loses at the next pass; the departure follows as 800.4a says.
#[test]
fn the_loss_returns_when_the_permanent_leaves() {
    let (mut w, o) = W::new(62);
    let cant = w.create(stub::NOBODY_LOSES, 0);
    w.lose_life(2, 20);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let _ = w.apply(&d, 0);
    assert!(w.live(2), "the blocked seat still plays");
    w.move_to(cant, zone::graveyard(0));
    let from = w.log.n;
    let Outcome::Decision(d) = w.step() else {
        panic!("no decision")
    };
    let _ = w.apply(&d, 0);
    let rows = w.rows(from);
    assert!(sba_pushes(rows) >= 1, "the loss checks again");
    let leaves: Vec<u64> = rows
        .iter()
        .filter(|e| e.event_kind() == Some(K::SeatLeaves))
        .map(|e| u64::from(e.b))
        .collect();
    assert_eq!(leaves, [1 << 2], "704.5a: seat 2 loses");
    assert!(!w.live(2));
}

/// CR 104.3a: a "you can't lose" entry protects only its controller; another
/// seat at 0 life still loses.
#[test]
fn a_you_entry_protects_only_its_controller() {
    let (mut w, o) = W::new(63);
    w.create(stub::SELF_CANT_LOSE, 0);
    w.lose_life(2, 20);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let from = w.log.n;
    let _ = w.apply(&d, 0);
    let rows = w.rows(from);
    let leaves: Vec<u64> = rows
        .iter()
        .filter(|e| e.event_kind() == Some(K::SeatLeaves))
        .map(|e| u64::from(e.b))
        .collect();
    assert_eq!(
        leaves,
        [1 << 2],
        "the controller's entry does not cover seat 2"
    );
    assert!(!w.live(2));
}

/// CR 104.3a, 704.3: a mixed pass drops the blocked seat from the candidates
/// and still lets the uncovered seat lose.
#[test]
fn a_mixed_pass_keeps_the_covered_seat_and_loses_the_other() {
    let (mut w, o) = W::new(64);
    w.create(stub::SELF_CANT_LOSE, 0);
    w.lose_life(0, 20);
    w.lose_life(2, 20);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let from = w.log.n;
    let _ = w.apply(&d, 0);
    let rows = w.rows(from);
    let leaves: Vec<u64> = rows
        .iter()
        .filter(|e| e.event_kind() == Some(K::SeatLeaves))
        .map(|e| u64::from(e.b))
        .collect();
    assert_eq!(leaves, [1 << 2], "only the uncovered seat loses");
    assert!(w.live(0), "the covered seat stays");
    assert!(!w.live(2));
}

/// CR 704.3, 704.5f: object checks of the same pass still run while a loss
/// is blocked: a 0-toughness creature is put into its owner's graveyard.
#[test]
fn object_checks_run_beside_a_blocked_loss() {
    let (mut w, o) = W::new(65);
    w.create(stub::NOBODY_LOSES, 0);
    let bear = w.create(BEAR, 1);
    let ev = Event::new(K::AddCounters, 0)
        .with_a(bear.to_u32())
        .with_c(u32::from(counter::MINUS_ONE) | 2 << 8);
    w.em(ev);
    w.lose_life(2, 20);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let _ = w.apply(&d, 0);
    let s = &w.g.slots[bear.slot as usize];
    assert_eq!(s.zone, zone::graveyard(1), "704.5f ran");
    assert!(w.live(2), "the blocked loss did not run");
}

/// CR 104.3a: a concession is not a loss the entry replaces, so a blocked
/// seat still leaves when it concedes.
#[test]
fn a_blocked_seat_still_concedes() {
    let (mut w, o) = W::new(66);
    w.create(stub::NOBODY_LOSES, 0);
    w.lose_life(2, 20);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let _ = w.apply(&d, 0);
    assert!(w.live(2));
    assert!(w.concede(2), "the concession departs");
    assert!(!w.live(2), "104.3a: the entry does not stop a concession");
}
