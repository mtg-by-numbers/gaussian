//! Inherent combat-damage triggers and departure handover for the monarch
//! (CR 726.2, 726.4) and the initiative (CR 727.2, 727.4). Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::control::game;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec;
use gx_core::trigger::inherent;
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == BEAR {
            Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            }
        } else {
            Face::default()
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
    ev: [Event; 1024],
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

impl W {
    fn new(seats: u8) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(1));
        g.header.seat_fields[0] = seats;
        for s in 0..usize::from(seats) {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 1024],
                n: 0,
            }),
            next: 0,
        }
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(BEAR) | u32::from(owner) << 24);
        let mut discard = Log {
            ev: [Event::ZERO; 1024],
            n: 0,
        };
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut discard, &ev, &[]).unwrap()
    }

    fn designate(&mut self, seat: u8, id: u8) {
        let ev = Event::new(K::Designate, 0)
            .with_seat(seat)
            .with_c(u32::from(id));
        let mut discard = Log {
            ev: [Event::ZERO; 1024],
            n: 0,
        };
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut discard, &ev, &[]).unwrap();
    }

    fn holds(&self, seat: usize, id: u8) -> bool {
        self.g.seats[seat].designations & (1 << id) != 0
    }

    fn act_rows(&mut self, rows: &[Event]) {
        let armed = gx_alloc::check::arm();
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
    }

    fn pending_rows(&self) -> Vec<(u8, u16, u32)> {
        self.g
            .pending
            .iter()
            .enumerate()
            .filter(|&(i, _)| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|(_, p)| (p.controller, p.ability, p.source))
            .collect()
    }

    fn step_decision(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let out =
            step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
                .unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        match out {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    fn apply_first(&mut self, d: &Decision) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let out = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            0,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        match out {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome: {other:?}"),
        }
    }
}

/// CR 726.2: "Whenever a creature deals combat damage to the monarch, its
/// controller becomes the monarch" — one sourceless trigger per creature,
/// controlled by the monarch. Non-combat and zero damage trigger nothing.
#[test]
fn monarch_combat_damage_triggers_once_per_creature() {
    let mut w = W::new(4);
    let a = w.bf(0);
    let b = w.bf(0);
    w.designate(1, designation::MONARCH);

    // Non-combat damage and zero combat damage do not trigger.
    w.act_rows(&[
        exec::damage(a.to_u32(), 1, 2, false),
        exec::damage(a.to_u32(), 1, 0, true),
    ]);
    assert!(w.pending_rows().is_empty(), "non-combat/zero must not pend");

    // Two creatures dealing combat damage to seat 1 pend two sourceless
    // triggers controlled by seat 1 (the monarch) naming seat 0.
    w.act_rows(&[
        exec::damage(a.to_u32(), 1, 2, true),
        exec::damage(b.to_u32(), 1, 2, true),
    ]);
    assert_eq!(
        w.pending_rows(),
        vec![
            (1, inherent::MONARCH_STEAL_BASE, 0),
            (1, inherent::MONARCH_STEAL_BASE, 0),
        ]
    );
}

/// CR 727.2: "Whenever one or more creatures a player controls deal combat
/// damage to the player who has the initiative, the controller of those
/// creatures takes the initiative" — one sourceless trigger per attacking
/// controller per batch, contrasting with monarch's per-creature trigger.
#[test]
fn initiative_combat_damage_batches_per_controller() {
    let mut w = W::new(4);
    let a = w.bf(0);
    let b = w.bf(0);
    w.designate(2, designation::MONARCH);
    w.designate(2, designation::INITIATIVE);

    // Non-combat damage does not trigger either.
    w.act_rows(&[exec::damage(a.to_u32(), 2, 2, false)]);
    assert!(w.pending_rows().is_empty());

    // Two creatures from seat 0 deal combat damage to seat 2:
    // 2 monarch triggers + 1 initiative trigger, all controlled by seat 2.
    w.act_rows(&[
        exec::damage(a.to_u32(), 2, 2, true),
        exec::damage(b.to_u32(), 2, 2, true),
    ]);
    assert_eq!(
        w.pending_rows(),
        vec![
            (2, inherent::MONARCH_STEAL_BASE, 0),
            (2, inherent::INITIATIVE_STEAL_BASE, 0),
            (2, inherent::MONARCH_STEAL_BASE, 0),
        ]
    );
}

/// CR 726.2 + 727.2: the sourceless combat-damage triggers go onto the stack,
/// wait for priority, and transfer the designation on resolution.
#[test]
fn combat_damage_steal_triggers_resolve_through_the_stack() {
    let mut w = W::new(4);
    let a = w.bf(0);
    w.designate(1, designation::MONARCH);
    w.designate(1, designation::INITIATIVE);

    // Enter p0 main1 so priority and TriggerOrder frames exist.
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        gx_core::control::turn::enter(&mut cx, gx_core::control::step::id::MAIN1).unwrap();
    }
    let d = w.step_decision();
    assert_eq!((d.seat, d.kind), (0, DecisionKind::Priority));

    // Deal combat damage from seat 0's creature to seat 1.
    w.act_rows(&[exec::damage(a.to_u32(), 1, 2, true)]);
    // Seat 1 still holds both while the triggers are pending/on the stack.
    assert!(w.holds(1, designation::MONARCH) && w.holds(1, designation::INITIATIVE));

    // Pass priority from seat 0 so the 117.5 loop runs TriggerOrder; seat 1
    // controls both triggers and is asked to order them.
    let d = w.apply_first(&d);
    assert_eq!(
        (d.seat, d.kind),
        (1, DecisionKind::TriggerOrder),
        "the damaged holder controls both sourceless triggers"
    );
    let mut d = w.apply_first(&d);
    // Now both triggers are on the stack; seat 1 still holds both until resolution.
    assert_eq!(d.kind, DecisionKind::Priority);
    assert!(w.holds(1, designation::MONARCH) && w.holds(1, designation::INITIATIVE));

    // Resolve both triggers (4 passes each).
    for _ in 0..8 {
        assert_eq!(d.kind, DecisionKind::Priority);
        d = w.apply_first(&d);
    }
    assert!(w.holds(0, designation::MONARCH) && !w.holds(1, designation::MONARCH));
    assert!(w.holds(0, designation::INITIATIVE) && !w.holds(1, designation::INITIATIVE));
}

/// CR 726.4, 727.4: in a two-seat game on the four-seat layout, when both
/// seats leave at once no unused seat (2 or 3) receives the designation.
/// The departure ends the game, so it is `GameOver` alone (#468) and the
/// leavers' own designations are not handed over either.
#[test]
fn two_seat_simultaneous_departure_hands_nothing_to_unused_seats() {
    let mut w = W::new(2);
    w.designate(0, designation::MONARCH);
    w.designate(1, designation::INITIATIVE);
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::leave(&mut cx, 0b11).unwrap();
    }
    for s in 2..4 {
        assert!(!w.holds(s, designation::MONARCH), "seat {s} monarch");
        assert!(!w.holds(s, designation::INITIATIVE), "seat {s} initiative");
    }
}
