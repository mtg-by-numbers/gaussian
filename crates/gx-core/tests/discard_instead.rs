//! The discard-instead replacement (`Repl::SelfDiscardedInstead`; CR 614.1a,
//! 701.9a, 113.6): a card an opponent's spell or ability makes its owner
//! discard goes onto the battlefield, as the compiled definition serves it: the
//! causer is the controller of the object the innermost `Resolve` frame
//! resolves, and a discard with no `Resolve` frame (the cleanup discard,
//! CR 514.1; a cost, CR 118.8) has none, even with an opponent's spell on the
//! stack. Every measured engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as c;
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Relation};
use gx_state::event::emit::{NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, frame_bytes, frame_set};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::ReplDef;

type St = n4::Store;
type Dv = n4::Derived;

/// An instant: the spell whose resolution causes the discard.
const SPELL: u16 = 1;
/// A creature card with the replacement.
const CARD: u16 = 2;
const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

struct Cards {
    discard: [ReplDef; 1],
}

impl Cards {
    fn new() -> Cards {
        let r = Repl::SelfDiscardedInstead {
            by: Relation::Opponent,
            to: Destination::BattlefieldYours,
        };
        let card = Card {
            types: vec![CardType::Creature],
            abilities: vec![Ability::Replacement(r)],
            ..Card::default()
        };
        let row = layout::compile(&card, &Subtypes::default()).expect("the card compiles");
        let [d] = row.repl.as_slice() else {
            panic!("one definition")
        };
        assert_eq!(d.kind, c::kind::ZONE_MOVE);
        let d = ReplDef {
            kind: K::ZoneMove,
            zq: d.zq,
            qualifier: d.qualifier,
            class: d.class,
            flags: d.flags,
            routine: d.routine,
            affected: d.affected,
            source: d.source,
        };
        Cards { discard: [d] }
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            SPELL => types::INSTANT,
            _ => types::CREATURE,
        };
        Face {
            types,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        if card == CARD { &self.discard } else { &[] }
    }
}

struct Log {
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, _ev: &Event) {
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
    prog: Cards,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
}

impl W {
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            prog: Cards::new(),
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log { n: 0 },
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.prog, &mut *w.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        for _ in 0..4000 {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &w.prog, &mut *w.x);
            let o =
                step::<Full, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut w.log, &mut env);
            let Outcome::Decision(d) = o.unwrap() else {
                panic!("no decision")
            };
            if d.kind == DecisionKind::Priority {
                return w;
            }
            let mut env = Env::new(&mut src, &w.prog, &mut *w.x);
            apply::<Full, dyn FullLog, St, StoreRng>(
                &mut w.g, &mut w.d, &mut w.log, &mut env, d.tag, 0,
            )
            .unwrap();
        }
        panic!("no priority")
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn find(&self, card: u16, owner: u8) -> ObjRef {
        let (i, s) = self
            .g
            .slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.card == card && s.owner() == owner && s.zone != zone::NONE)
            .expect("the card is in the game");
        ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        }
    }

    /// Puts `card` of `owner` into zone `to` under its owner's control (setup).
    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let o = self.find(card, owner);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
        let r = self.em(ev);
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        r
    }

    /// Opens a `Resolve` frame over stack object `obj`: `obj` is resolving.
    fn resolving(&mut self, obj: ObjRef) {
        let push = Event::new(K::FramePush, 0)
            .with_a(NO_BODY)
            .with_c(frame_bytes(RESOLVE_KIND, FrameResolve::SIZE, 0));
        self.em(push);
        let at = usize::from(self.g.control.top) + RESOLVE_OBJ;
        let v = u64::from(obj.to_u32());
        self.em(Event::new(K::FrameSet, 0)
            .with_b(v as u32)
            .with_a((v >> 32) as u32)
            .with_c(frame_set(at as u16, 4)));
        let ctl = self.g.slots[usize::from(obj.slot)].controller();
        let at = usize::from(self.g.control.top) + offset_of!(FrameResolve, ctl);
        self.em(Event::new(K::FrameSet, 0)
            .with_b(u32::from(ctl))
            .with_c(frame_set(at as u16, 1)));
    }

    /// Discards `o` of `owner` through the replacement rules, armed.
    fn discard(&mut self, o: ObjRef, owner: u8) {
        let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        let rows = [Event::zone_move(0, o.to_u32(), to, Cause::Discard)];
        let p = Proposal {
            events: &rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let out = act::act_observed::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            p,
            &mut NoObserve,
        )
        .expect("act");
        assert_eq!(armed.disarm(), 0, "no allocation");
        assert!(matches!(out, Acted::Done { .. }));
    }

    /// The zone and controller of the live `card` of `owner`.
    fn at(&self, card: u16, owner: u8) -> (u8, u8) {
        let s = &self.g.slots[usize::from(self.find(card, owner).slot)];
        (s.zone, s.controller())
    }
}

/// CR 614.1a, 701.9a, 110.2: an opponent's resolving spell makes the owner
/// discard it: it enters the battlefield under its owner's control.
#[test]
fn an_opponents_discard_puts_the_card_onto_the_battlefield() {
    let n = n4::N;
    let mut w = W::new(31);
    let spell = w.put(SPELL, 0, zone::stack(n));
    let o = w.put(CARD, 1, zone::hand(1));
    w.resolving(spell);
    w.discard(o, 1);
    assert_eq!(w.at(CARD, 1), (zone::battlefield(n), 1));
}

/// CR 614.1a, 701.9a: its owner's own resolving spell does not.
#[test]
fn its_owners_own_discard_does_not() {
    let n = n4::N;
    let mut w = W::new(32);
    let spell = w.put(SPELL, 1, zone::stack(n));
    let o = w.put(CARD, 1, zone::hand(1));
    w.resolving(spell);
    w.discard(o, 1);
    assert_eq!(w.at(CARD, 1).0, zone::graveyard(1));
}

/// CR 514.1: the cleanup discard has no causing spell or ability.
#[test]
fn the_cleanup_discard_does_not() {
    let mut w = W::new(33);
    let o = w.put(CARD, 1, zone::hand(1));
    w.discard(o, 1);
    assert_eq!(w.at(CARD, 1).0, zone::graveyard(1));
}

/// CR 118.8, 614.1a: a discard paid as a cost while an opponent's spell waits
/// on the stack is not caused by that spell: the top of the stack is not the
/// causer (no `stack.first()` fallback).
#[test]
fn a_discard_paid_as_a_cost_with_an_opponents_spell_on_the_stack_does_not() {
    let n = n4::N;
    let mut w = W::new(34);
    w.put(SPELL, 0, zone::stack(n));
    let o = w.put(CARD, 1, zone::hand(1));
    w.discard(o, 1);
    assert_eq!(w.at(CARD, 1).0, zone::graveyard(1));
}
