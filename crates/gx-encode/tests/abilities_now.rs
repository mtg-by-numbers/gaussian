//! The activated abilities an object has now ([`SeatView::abilities_now`]) and the crew power that
//! [`SeatView::paying`] reads from them (CR 702.122a): those of the face that is up (712.6d) or of
//! the face a copy has (707.2), then those an effect gives (113.10a), numbered as the engine numbers
//! them in an `ACTIVATE` action. Invented cards; the activation is the engine's own.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::step::id::MAIN1;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, activate, apply, step,
};
use gx_core::legal::{self, class, code};
use gx_encode::facts::CardFacts;
use gx_encode::view::{Board, Paying, Pending, SeatView};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, leg};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Op as CeOp, Part, Program, Static, copy_val, layer, layout};
use gx_view::derive::{Buffer, ViewId};
use gx_prog::subtype_kinds::ty;

/// An artifact with crew 3, and crew 1 on its back face.
const VEHICLE: u16 = 1;
/// "Artifacts have crew 2."
const GIVER: u16 = 2;
const PLAIN: u16 = 3;
const BODY: u16 = 4;
const CARDS: u16 = 4;

const CREW3: u16 = 7;
const CREW1: u16 = 8;
const CREW2: u16 = 9;
const COPY: u16 = 109;
const LOSE_ALL: u16 = 110;

const fn crew(n: u16) -> [Leg; 1] {
    [Leg {
        kind: leg::TAP_POWER,
        n,
        filter: Filter::ANY,
    }]
}
const LEGS: [[Leg; 1]; 3] = [crew(3), crew(1), crew(2)];
const GIVES: [Static; 1] = [Static {
    routine: 100,
    parts: 1,
    zones: 0,
}];

struct Book([Op; 2]);

impl Program for Book {
    fn layout(&self, card: u16) -> u8 {
        if card == VEHICLE {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, size) = match card {
            BODY => (ty::CREATURE, 1),
            GIVER => (ty::ENCHANTMENT, 0),
            _ => (ty::ARTIFACT, 0),
        };
        Face {
            types,
            power: size,
            toughness: size,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == GIVER { &GIVES } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (layer, op, arg, types_any) = match (routine, i) {
            (100, 0) => (layer::L6, CeOp::GrantActivated, CREW2.into(), ty::ARTIFACT),
            (COPY, 0) => (layer::L1A, CeOp::Copy, 0, 0),
            (LOSE_ALL, 0) => (layer::L6, CeOp::RemoveAll, 0, 0),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: gx_view::ce::part::Filter {
                types_any,
                ..Default::default()
            },
        })
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (card == VEHICLE && i == 0)
            .then(|| self.ability_by_routine(if face == 0 { CREW3 } else { CREW1 }))
            .flatten()
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let costs = LEGS.get(usize::from(routine.checked_sub(CREW3)?))?;
        Some(Ability {
            effect: Spell {
                ops: &self.0,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            ..Ability::default()
        })
    }
}

struct World {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
    facts: CardFacts,
    effects: u32,
}

impl World {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 2];
        assemble("RET", &mut ops).unwrap();
        let book = Book(ops);
        let facts = CardFacts::build(&book, CARDS);
        let mut w = Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            facts,
            effects: 0,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 2] = [&[PLAIN; 20]; 2];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        w.with(|cx| game::start(cx, &setup).unwrap());
        w
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut env,
        ))
    }

    fn emit(&mut self, ev: &Event, payload: &[u16]) -> ObjRef {
        emit::<NoJournal, (), _>(&mut *self.g, &mut *self.d, &mut (), ev, payload).unwrap()
    }

    fn put(&mut self, card: u16) -> ObjRef {
        let slot = (0..n4::S).find(|&i| zone::bit(&self.g.free, i)).unwrap() as u32;
        let to = pack_dest(zone::battlefield(4), Pos::Top);
        let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(card.into());
        self.emit(&ev, &[])
    }

    /// An effect of `routine` in `layer` on `on`.
    fn effect(&mut self, on: ObjRef, routine: u16, layer: u8, copied: Option<(u16, u8)>) {
        let mut r = CeRecord::ZERO;
        (r.src, r.scope, r.routine) = (on.to_u32(), on.to_u32(), routine);
        (r.layer, r.dur_kind) = (layer, dur::INDEFINITE);
        if let Some((card, face)) = copied {
            r.set_flags(ce_flag::COPY);
            r.regs = copy_val::to_regs(copy_val::pack(card, face, 0));
        }
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut words));
        self.effects += 1;
        self.emit(&Event::new(K::CeAdd, 0).with_c(self.effects - 1), &words);
    }

    fn next(&mut self, answer: Option<(&Decision, u32)>) -> Decision {
        let i = answer.map(|(d, c)| {
            let at = self.codes(d).iter().position(|&x| x == c);
            at.expect("offered") as u16
        });
        let o = self.with(|cx| {
            let (g, d, env) = (&mut *cx.g, &mut *cx.d, &mut *cx.env);
            match answer.zip(i) {
                None => step::<NoJournal, _, _, _>(g, d, &mut (), env),
                Some(((at, _), i)) => apply::<NoJournal, _, _, _>(g, d, &mut (), env, at.tag, i),
            }
        });
        match o.unwrap() {
            Outcome::Decision(d) => d,
            o => panic!("no decision: {o:?}"),
        }
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut out = vec![0; usize::from(d.count)];
            legal::enumerate(cx, f, d.kind, &mut legal::Sink::all(&mut out));
            out
        })
    }

    /// What seat 0 reads with the view current.
    fn read<R>(&mut self, f: impl FnOnce(&SeatView<'_>, &CardFacts) -> R) -> R {
        self.with(|cx| cx.pull(ViewId::Chars).unwrap());
        let v = SeatView::new(Board::from_ref(&*self.g, Some(self.d.view())), 0);
        f(&v, &self.facts)
    }

    /// The crew abilities of `o` now: their numbers and powers.
    fn crews(&mut self, o: ObjRef) -> Vec<(u8, u16)> {
        let bf = zone::battlefield(4);
        let r = self.g.regions_ref();
        let all = zone::segment(r.order, r.zones, r.index, bf);
        let at = all.iter().position(|&s| s == o.slot).unwrap() as u16;
        self.read(|v, facts| {
            let mut out = Vec::with_capacity(8);
            let armed = gx_alloc::check::arm();
            v.abilities_now(at, facts, |i, a| out.push((i, a.crew.expect("crew").1)));
            drop(armed);
            out
        })
    }
}

/// The power left that the view reads as ability `i` of the vehicle is paid, pick by pick.
fn power_left(giver: bool, i: u8) -> Vec<Option<i32>> {
    let mut w = World::new();
    let vehicle = w.put(VEHICLE);
    for _ in 0..4 {
        w.put(BODY);
    }
    if giver {
        w.put(GIVER);
    }
    let mut d = w.next(None);
    while !(d.kind == DecisionKind::Priority && d.seat == 0 && w.g.turn_plan.cursor == MAIN1) {
        let first = w.codes(&d)[0];
        d = w.next(Some((&d, first)));
    }
    d = w.next(Some((
        &d,
        code(class::ACTIVATE, activate::operand(vehicle.slot, i)),
    )));
    let mut left = Vec::new();
    while d.kind == DecisionKind::Choose {
        let codes = w.codes(&d);
        let paying = w.read(|v, facts| v.paying(&Pending::of(&d, &codes).with_facts(facts)));
        left.push(paying.and_then(|Paying { power }| power));
        let done = code(class::DONE, 0);
        let pick = if codes.contains(&done) { done } else { codes[0] };
        d = w.next(Some((&d, pick)));
    }
    left
}

#[test]
fn a_given_crew_ability_says_the_power_left() {
    assert_eq!(power_left(false, 0), [Some(3), Some(2), Some(1), Some(0)]);
    assert_eq!(power_left(true, 0), [Some(3), Some(2), Some(1), Some(0)]);
    // CR 113.10a: the given ability is number 1, after the one the face prints.
    assert_eq!(power_left(true, 1), [Some(2), Some(1), Some(0)]);
}

#[test]
fn the_abilities_are_those_of_the_face_up_the_copy_and_the_effects() {
    let mut w = World::new();
    let (vehicle, plain) = (w.put(VEHICLE), w.put(PLAIN));
    assert_eq!((w.crews(vehicle), w.crews(plain)), (vec![(0, 3)], vec![]));
    // CR 712.6d: the back face is up.
    w.emit(&Event::new(K::SetFace, 0).with_a(vehicle.to_u32()).with_c(1), &[]);
    assert_eq!(w.crews(vehicle), [(0, 1)]);
    // CR 707.2: it is a copy of the front.
    w.effect(plain, COPY, layer::L1A, Some((VEHICLE, 0)));
    assert_eq!(w.crews(plain), [(0, 3)]);
    w.put(GIVER);
    assert_eq!(w.crews(vehicle), [(0, 1), (1, 2)]);
    assert_eq!(w.crews(plain), [(0, 3), (1, 2)]);
    // CR 613.1f: what it had is gone, the numbers of what it gets after stay.
    w.effect(plain, LOSE_ALL, layer::L6, None);
    assert_eq!(w.crews(plain), []);
    w.put(GIVER);
    assert_eq!(w.crews(plain), [(1, 2)]);
    // CR 708.2a: face down it prints none.
    w.emit(&Event::new(K::TurnFaceDown, 0).with_a(vehicle.to_u32()), &[]);
    assert_ne!(w.g.slots[usize::from(vehicle.slot)].status & status::FACE_DOWN, 0);
    assert_eq!(w.crews(vehicle), []);
}
