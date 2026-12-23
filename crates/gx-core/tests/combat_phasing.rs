//! Phasing out and combat (CR 506.4, 702.26b; 10 "Combat check"): a
//! combatant that phases out leaves combat in the batch of its `PhaseOut`
//! row. Every `act` call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;

/// Invented card: a 2/2 creature.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            BEAR => Face {
                types: 1 << 3,
                power: 2,
                toughness: 2,
                name: card as u32,
                ..Face::default()
            },
            _ => Face::default(),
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

/// A `Full` log of fixed size.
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
        let mut o = w.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { break };
            if d.kind == DecisionKind::Priority {
                break;
            }
            o = w.apply(&d, 0);
        }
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

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    /// Puts `card` onto the battlefield under `owner`, not summoning sick.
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
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    /// Declares `a` an attacker of seat `target` (508.1a).
    fn attack(&mut self, a: ObjRef, target: u8) {
        self.em(Event::new(K::DeclareAttacker, 1)
            .with_a(a.to_u32())
            .with_b(u32::from(target)));
    }

    /// Declares `b` a blocker of attacker `a` (509.1a).
    fn block(&mut self, b: ObjRef, a: ObjRef) {
        self.em(Event::new(K::DeclareBlocker, 1)
            .with_a(b.to_u32())
            .with_b(a.to_u32()));
    }

    /// One `PhaseOut` of `o` through `act`, armed; returns its log row.
    fn phase_out(&mut self, o: ObjRef) -> usize {
        let ev = Event::new(K::PhaseOut, 0).with_a(o.to_u32());
        let from = self.log.n;
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap();
        (from..self.log.n)
            .find(|&i| self.log.ev[i].event_kind() == Some(K::PhaseOut))
            .expect("the PhaseOut was logged")
    }

    /// Combatant rows still live (removed rows are zeroed, not compacted).
    fn live_combatants(&mut self) -> usize {
        self.g
            .regions()
            .combatants
            .iter()
            .filter(|c| c.obj != 0)
            .count()
    }

    /// The batch id of the first `RemoveFromCombat` for `o` since row `from`.
    fn removed_in(&self, from: usize, o: ObjRef) -> Option<u16> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .find(|e| e.event_kind() == Some(K::RemoveFromCombat) && e.a == o.to_u32())
            .map(|e| e.batch)
    }
}

/// CR 506.4, 702.26b: an attacker that phases out is removed from combat in
/// the batch of its `PhaseOut` row, with no step between; another attacker stays.
#[test]
fn a_phased_out_attacker_leaves_combat_in_its_batch() {
    let mut w = W::new(3);
    let a = w.active();
    let def = u8::from(a == 0);
    let bear = w.create(BEAR, a);
    let other = w.create(BEAR, a);
    w.attack(bear, def);
    w.attack(other, def);
    assert_eq!(w.live_combatants(), 2);
    let at = w.phase_out(bear);
    let batch = w.log.ev[at].batch;
    assert_eq!(
        w.removed_in(at, bear),
        Some(batch),
        "same batch as the PhaseOut"
    );
    assert_eq!(w.removed_in(at, other), None);
    assert_eq!(w.live_combatants(), 1);
    assert_eq!(w.g.slots[bear.slot as usize].status & status::ATTACKING, 0);
}

/// CR 506.4, 702.26b: a blocker that phases out is removed from combat in
/// the batch of its `PhaseOut` row; its attacker stays in combat.
#[test]
fn a_phased_out_blocker_leaves_combat_in_its_batch() {
    let mut w = W::new(5);
    let a = w.active();
    let def = u8::from(a == 0);
    let atk = w.create(BEAR, a);
    let wall = w.create(BEAR, def);
    w.attack(atk, def);
    w.block(wall, atk);
    assert_eq!(w.live_combatants(), 2);
    let at = w.phase_out(wall);
    let batch = w.log.ev[at].batch;
    assert_eq!(
        w.removed_in(at, wall),
        Some(batch),
        "same batch as the PhaseOut"
    );
    assert_eq!(w.removed_in(at, atk), None);
    assert_eq!(w.live_combatants(), 1);
    assert_eq!(w.g.slots[wall.slot as usize].status & status::BLOCKING, 0);
}
