//! Enlist as an optional attack cost with a keyword trigger (CR 702.154a-c,
//! 508.1g, 302.6, 608.2h; docs/rules/702-b-statics.md): one pick list per
//! enlist attacker, the tap at the pick, the +X/+0 pump read at resolution, and
//! the exclusions (attackers, summoning-sick creatures).
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_prog::again::Again;
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::filter::Filter;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;

const HERALD: u16 = 201; // a 2/2 with enlist
const BRUTE: u16 = 202; // a plain 4/4
const PEON: u16 = 203; // a plain 1/1
const WATCH: u16 = 204; // a 2/2 with vigilance
const DASHER: u16 = 205; // a 3/3 with haste
const ECHO: u16 = 206; // makes its controller's triggers happen once more

const CHK_ENLIST: [Check; 1] = [Check {
    kind: Kind::MayEnlist,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
    who: Filter::ANY,
    by: Filter::ANY,
    ..Check::NONE
}];

/// The program: an enlist creature and plain and keyword creatures.
struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness, keywords) = match card {
            HERALD => (ty::CREATURE, 2, 2, 0),
            BRUTE => (ty::CREATURE, 4, 4, 0),
            PEON => (ty::CREATURE, 1, 1, 0),
            WATCH => (ty::CREATURE, 2, 2, kw::VIGILANCE),
            DASHER => (ty::CREATURE, 3, 3, kw::HASTE),
            ECHO => (ty::ARTIFACT, 0, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            keywords,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn has_trigger_again(&self) -> bool {
        true
    }

    fn trigger_again(&self, card: u16, _: u8, k: u8) -> Option<Again> {
        (card == ECHO && k == 0).then_some(Again {
            sources: Filter::ANY,
            cause: None,
            when: None,
            seat: None,
            word: None,
            never: false,
            granted: false,
        })
    }

    fn has_combat_checks(&self) -> bool {
        true
    }

    fn combat_checks(&self, card: u16, _: u8) -> &[Check] {
        match card {
            HERALD => &CHK_ENLIST,
            _ => &[],
        }
    }
}

/// A four-seat game over the [`Book`] program.
struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u16,
}

/// Runs one engine call armed with zero allocations.
fn armed<R>(f: impl FnOnce() -> R) -> R {
    let armed = gx_alloc::check::arm();
    let r = f();
    assert_eq!(armed.disarm(), 0, "the engine allocated");
    r
}

impl W {
    /// Starts the four-seat game and steps to the first priority.
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book,
            next: 400,
        };
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        let decks: [&[u16]; 4] = [&[1; 12]; 4];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        w.to(DecisionKind::Priority);
        w
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn apply(&mut self, d: Option<(&Decision, u16)>) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, dv) = (&mut self.g, &mut self.d);
        armed(|| match d {
            Some((d, i)) => apply::<Undo, (), St, StoreRng>(g, dv, &mut (), &mut env, d.tag, i),
            None => step::<Undo, (), St, StoreRng>(g, dv, &mut (), &mut env),
        })
        .unwrap()
    }

    /// Takes the first listed answer until the next decision of `kind`.
    fn to(&mut self, kind: DecisionKind) -> Decision {
        let mut o = self.apply(None);
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("no {kind:?}: {o:?}");
            };
            if d.kind == kind {
                return d;
            }
            o = self.apply(Some((&d, 0)));
        }
        panic!("no {kind:?}");
    }

    /// Puts `card` on the battlefield under `owner`, untapped and not sick.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = gx_state::event::emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }

    /// The codes the engine lists for decision `d`.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        (0..d.count)
            .map(|i| gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap())
            .collect()
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes.iter().position(|&c| c == want);
        let i = i.unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        match self.apply(Some((d, i as u16))) {
            Outcome::Decision(d) => d,
            o => panic!("the game ended: {o:?}"),
        }
    }

    /// Power and toughness of `o` now.
    fn stats(&mut self, o: ObjRef) -> (i16, i16) {
        chars::pull(&*self.g, &mut *self.d, &self.book, &mut *self.x).unwrap();
        let (v, s) = (Buffer::view(&*self.d), usize::from(o.slot));
        (
            chars::power(&v, s).unwrap(),
            chars::toughness(&v, s).unwrap(),
        )
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].status & status::TAPPED != 0
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    /// Declares each `(creature, seat)` and finishes the declaration; returns
    /// the next decision.
    fn declare(&mut self, attackers: &[(ObjRef, u8)]) -> Decision {
        let mut d = self.to(DecisionKind::DeclareAttackers);
        for &(o, t) in attackers {
            let arg = gx_core::control::combat::operand(o.slot, u32::from(t));
            d = self.pick(&d, code(class::ATTACK, arg));
            // With no creature left to declare the engine closes the declaration.
            if d.kind != DecisionKind::DeclareAttackers {
                return d;
            }
        }
        self.pick(&d, code(class::DONE, 0))
    }

    /// Takes the first answer, passing priority, until the stack is empty.
    fn resolve_all(&mut self, mut d: Decision) {
        for _ in 0..40 {
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            let want = self.codes(&d)[0];
            d = self.pick(&d, want);
        }
        panic!("the stack never emptied");
    }
}

/// The `CHOOSE` code that picks the creature in `o`'s slot.
fn pick_code(o: ObjRef) -> u32 {
    code(class::CHOOSE, OBJECT_BASE + u32::from(o.slot))
}

const NO: u32 = 0x5000_0000;

/// A game at its first priority, its active seat and the seat it attacks.
fn game(seed: u64) -> (W, u8, u8) {
    let mut w = W::new(seed);
    let a = w.active();
    (w, a, (a + 1) % 4)
}

/// CR 702.154a, 702.154c: the pick list is "do not enlist" then each untapped
/// creature the seat controls that is not attacking, in slot order; the
/// attacker itself is never listed.
#[test]
fn enlist_offers_no_and_each_untapped_nonattacking_creature() {
    let (mut w, a, t) = game(41);
    let herald = w.create(HERALD, a);
    let brute = w.create(BRUTE, a);
    let peon = w.create(PEON, a);
    w.create(BRUTE, t);
    let d = w.declare(&[(herald, t)]);
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(w.codes(&d), vec![NO, pick_code(brute), pick_code(peon)]);
}

/// CR 302.6, 702.154a: a creature that came under its controller's control
/// this turn is offered only with haste.
#[test]
fn enlist_does_not_offer_a_sick_creature_without_haste() {
    let (mut w, a, t) = game(42);
    let herald = w.create(HERALD, a);
    let sick = w.create(BRUTE, a);
    let hasty = w.create(DASHER, a);
    w.g.slots[usize::from(sick.slot)].status |= status::SICK;
    w.g.slots[usize::from(hasty.slot)].status |= status::SICK;
    let d = w.declare(&[(herald, t)]);
    assert_eq!(w.codes(&d), vec![NO, pick_code(hasty)]);
}

/// CR 702.154c: an attacking creature is never enlisted, a vigilance attacker
/// that stays untapped included.
#[test]
fn enlist_does_not_offer_a_vigilance_attacker() {
    let (mut w, a, t) = game(43);
    let herald = w.create(HERALD, a);
    let watch = w.create(WATCH, a);
    let peon = w.create(PEON, a);
    let d = w.declare(&[(herald, t), (watch, t)]);
    assert!(!w.tapped(watch), "a vigilance attacker stays untapped");
    assert_eq!(w.codes(&d), vec![NO, pick_code(peon)]);
}

/// CR 702.154a, 608.2h, 613.4c: the pick taps the creature at once, and the
/// attacker gets +X/+0 for the tapped creature's power as the trigger resolves.
#[test]
fn enlist_taps_the_pick_and_pumps_by_its_power_at_resolution() {
    let (mut w, a, t) = game(44);
    let herald = w.create(HERALD, a);
    let brute = w.create(BRUTE, a);
    let d = w.declare(&[(herald, t)]);
    assert!(!w.tapped(brute));
    let d = w.pick(&d, pick_code(brute));
    assert!(w.tapped(brute), "the pick taps the creature");
    // CR 608.2h: a counter put on it after the trigger pends still counts.
    let add = Event::new(K::AddCounters, 0)
        .with_a(brute.to_u32())
        .with_c(1 | 1 << 8);
    gx_state::event::emit::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &add, &[]).unwrap();
    w.resolve_all(d);
    assert_eq!(w.stats(herald), (7, 2), "2 + the tapped creature's 5");
}

/// CR 603.2d, 702.154a: enlist holds a triggered ability of the attacker, so a
/// permanent that makes it trigger an additional time doubles the pump.
#[test]
fn an_enlist_trigger_made_to_happen_again_pumps_twice() {
    let (mut w, a, t) = game(46);
    let herald = w.create(HERALD, a);
    let brute = w.create(BRUTE, a);
    w.create(ECHO, a);
    let d = w.declare(&[(herald, t)]);
    let d = w.pick(&d, pick_code(brute));
    w.resolve_all(d);
    assert_eq!(w.stats(herald), (10, 2), "2 + 4 + 4");
}

/// CR 702.154a: declining the enlist cost pends no trigger and taps nothing.
#[test]
fn declining_enlist_pends_nothing() {
    let (mut w, a, t) = game(45);
    let herald = w.create(HERALD, a);
    let brute = w.create(BRUTE, a);
    let d = w.declare(&[(herald, t)]);
    let d = w.pick(&d, NO);
    assert!(!w.tapped(brute));
    assert_eq!((d.kind, w.stack_len()), (DecisionKind::Priority, 0));
    assert_eq!(w.stats(herald), (2, 2));
}
