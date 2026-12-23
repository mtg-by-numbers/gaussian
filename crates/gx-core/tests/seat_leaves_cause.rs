//! `SeatLeaves` one-seat-per-row and cause tests (CR 104.3a, 104.3b, 616.1,
//! 704.5a; #423).

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::layout::types;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::replace;
use gx_state::event::emit::{EmitStore, leave_cause};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::Buffer;
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const NOBODY_LOSES: u16 = stub::NOBODY_LOSES;
const SELF_CANT_LOSE: u16 = stub::SELF_CANT_LOSE;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let card_types = match card {
            BEAR => types::CREATURE,
            _ => types::ARTIFACT,
        };
        let pt = if card_types == types::ARTIFACT { 0 } else { 2 };
        Face {
            types: card_types,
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

static PROG: LazyLock<Cards> = LazyLock::new(|| Cards);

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
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        if m.ring_tail <= self.n as u64 {
            Ok(())
        } else {
            Err(FullLogError::Ahead {
                mark: m.ring_tail,
                tail: self.n as u64,
            })
        }
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.check(m)?;
        self.n = m.ring_tail as usize;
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
        let mut env = Env::new(&mut src, &*PROG, &mut *w.x);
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
        let mut env = Env::new(&mut src, &*PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*PROG, &mut *self.x);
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

    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn concede(&mut self, seat: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        game::leave(&mut cx, 1 << seat).unwrap()
    }

    fn rows(&self, from: usize, kind: K) -> Vec<Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .copied()
            .filter(|e| e.event_kind() == Some(kind))
            .collect()
    }

    fn live(&mut self, seat: u8) -> bool {
        self.g.regions().header.seat_fields[4] & 1 << seat == 0
    }
}

/// CR 104.3b, 704.5a: two seats at 0 life in one SBA pass when only seat 0
/// controls `SELF_CANT_LOSE`: seat 0 stays and seat 1 leaves.
#[test]
fn two_losers_one_protected() {
    let mut w = W::new(10);
    w.create(SELF_CANT_LOSE, 0, 0);
    w.em(Event::lose_life(0, 0, 20, 0));
    w.em(Event::lose_life(0, 1, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert!(w.live(0), "seat 0 is protected by SELF_CANT_LOSE");
    assert!(!w.live(1), "seat 1 is not protected and must leave");
    assert!(w.live(2) && w.live(3));
    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 1, "only seat 1 leaves: {leaves:?}");
    assert_eq!(leaves[0].b, 1 << 1);
    assert_eq!(leaves[0].cause, leave_cause::LOSE);
}

/// CR 616.1: the decider of a `SeatLeaves` row for seat 2 is seat 2, not the active player.
/// A legacy multi-seat mask affects nothing and falls back to the active player.
#[test]
fn a_loss_row_is_decided_by_the_losing_seat() {
    let mut w = W::new(11);
    let active = w.g.turn_plan.active;
    let target = if active == 2 { 1 } else { 2 };
    let ev = Event::new(K::SeatLeaves, 0)
        .with_b(1u32 << target)
        .with_cause(leave_cause::LOSE);
    let v = w.d.view();
    assert_eq!(replace::affected(&ev), replace::Affected::Seat(target));
    assert_eq!(replace::decider(&mut *w.g, &v, &ev), target);
    let multi = Event::new(K::SeatLeaves, 0)
        .with_b((1u32 << 1) | (1u32 << 2))
        .with_cause(leave_cause::LOSE);
    assert_eq!(replace::affected(&multi), replace::Affected::Nothing);
    assert_eq!(replace::decider(&mut *w.g, &v, &multi), active);
}

/// CR 704.5a: two losers in one SBA pass stage two `SeatLeaves` rows, each with
/// one bit in `b` and cause `LOSE`.
#[test]
fn the_sba_pass_stages_one_row_per_loser() {
    let mut w = W::new(2);
    w.em(Event::lose_life(0, 1, 20, 0));
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 2, "one row per loser: {leaves:?}");
    assert_eq!(leaves[0].b, 1 << 1);
    assert_eq!(leaves[0].cause, leave_cause::LOSE);
    assert_eq!(leaves[1].b, 1 << 3);
    assert_eq!(leaves[1].cause, leave_cause::LOSE);
}

/// CR 104.3a: a concession carries cause `CONCEDE` and `NOBODY_LOSES` (qualifier
/// `LOST`) does not drop it, while a concession by `SELF_CANT_LOSE`'s owner
/// still leaves.
#[test]
fn concession_is_not_prevented_by_cant_lose() {
    let mut w = W::new(3);
    w.create(NOBODY_LOSES, 0, 0);
    w.create(SELF_CANT_LOSE, 2, 0);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    assert!(w.concede(3));
    assert_eq!(armed.disarm(), 0);
    assert!(!w.live(3), "104.3a: NOBODY_LOSES cannot stop a concession");
    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 1, "one concession row: {leaves:?}");
    assert_eq!(leaves[0].b, 1 << 3);
    assert_eq!(leaves[0].cause, leave_cause::CONCEDE);

    let from2 = w.log.n;
    let armed = gx_alloc::check::arm();
    assert!(w.concede(2));
    assert_eq!(armed.disarm(), 0);
    assert!(
        !w.live(2),
        "104.3a: SELF_CANT_LOSE cannot stop a concession"
    );
    let leaves2 = w.rows(from2, K::SeatLeaves);
    assert_eq!(leaves2.len(), 1, "one concession row: {leaves2:?}");
    assert_eq!(leaves2[0].b, 1 << 2);
    assert_eq!(leaves2[0].cause, leave_cause::CONCEDE);
}
