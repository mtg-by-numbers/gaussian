//! Stun counters (CR 122.1d): a permanent with one is not untapped by its
//! controller's untap step; one stun counter is removed instead, and it
//! untaps once none is left. The stun counter here sits in the counter spill
//! chain, past the slot's three inline cells, so the read that finds it walks
//! the chain.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::sba_cand::counter::{self, MINUS_ONE, PLUS_ONE, STUN};

type St = n4::Store;
type Dv = n4::Derived;

const STAND_IN_CARD: u16 = 201;
/// Loyalty is the third inline counter kind; the stun counter is the fourth,
/// so it goes to the spill pool.
const LOYALTY: u8 = 3;

/// One invented creature, no abilities.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card != STAND_IN_CARD {
            return Face::default();
        }
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
}

static PROG: Cards = Cards;

struct Log {
    rows: Vec<u8>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.rows.len() < self.rows.capacity() {
            self.rows.push(ev.kind);
        }
    }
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u32,
}

const DECK: [u16; 30] = [1; 30];

impl W {
    fn new() -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                rows: Vec::with_capacity(8192),
            },
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            0,
        )
        .unwrap()
    }

    /// Card `STAND_IN_CARD` on the battlefield under `ctl`.
    fn create(&mut self, ctl: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(STAND_IN_CARD) | u32::from(ctl) << 24);
        let o = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        self.g.slots[o.slot as usize].set_controller(ctl);
        o
    }

    fn tap(&mut self, o: ObjRef) {
        let ev = Event::tap(0, o.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
    }

    /// Puts `n` counters of kind `id` on `o`.
    fn add(&mut self, o: ObjRef, id: u8, n: u32) {
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(u32::from(id) | n << 8);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::TAPPED != 0
    }

    fn count(&self, o: ObjRef, id: u8) -> u32 {
        counter::counters_in(&self.g.counter_spill, &self.g.slots[o.slot as usize], id)
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    /// Passes until `seat`'s next turn begins and reaches its first priority.
    fn next_turn_priority(&mut self, mut d: Decision, seat: u8) -> Decision {
        let from = self.log.rows.len();
        let began = |w: &W| w.log.rows[from..].contains(&(K::TurnBegin as u8));
        for _ in 0..10_000 {
            let live = self.active();
            if d.kind == DecisionKind::Priority && d.seat == seat && live == seat && began(self) {
                return d;
            }
            d = decision(self.apply(&d));
        }
        panic!("no next turn for seat {seat}");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 122.1d: the stun counter sits past the three inline counter kinds, so
/// the untap step reads the spill chain. Two untap steps remove one stun
/// counter each and leave the permanent tapped; the third untaps it. The
/// counter reads and every untap step allocate nothing.
#[test]
fn a_spilled_stun_counter_holds_the_permanent_tapped() {
    let mut w = W::new();
    let mut d = decision(w.step());
    for _ in 0..2000 {
        if d.kind == DecisionKind::Priority {
            break;
        }
        d = decision(w.apply(&d));
    }
    let a = d.seat;
    let b = (a + 1) % 4;

    let host = w.create(b);
    w.tap(host);
    // Three inline kinds first, so the stun counter takes the spill chain.
    w.add(host, PLUS_ONE, 1);
    w.add(host, MINUS_ONE, 1);
    w.add(host, LOYALTY, 1);
    w.add(host, STUN, 2);
    assert_eq!(
        w.count(host, STUN),
        2,
        "the stun counter is on the permanent"
    );

    let armed = gx_alloc::check::arm();
    let d = w.next_turn_priority(d, b);
    assert_eq!(armed.disarm(), 0, "the untap step allocated");
    assert!(w.tapped(host), "a stun counter holds it tapped");
    assert_eq!(w.count(host, STUN), 1, "one stun counter was removed");

    let d = w.next_turn_priority(d, b);
    assert!(w.tapped(host), "still tapped with the last stun counter");
    assert_eq!(w.count(host, STUN), 0, "the second was removed");

    let d = w.next_turn_priority(d, b);
    assert!(!w.tapped(host), "it untaps once no stun counter is left");
    let _ = d;
}
