//! Activation cost parts are payable together (docs/hld/05-cast-resolve.md
//! "Activation cost parts"; CR 602.2b, 119.4, 118.3, 701.21a; backlog B14):
//! two life legs sum, the source is no candidate for another leg when it is
//! sacrificed as "this", legs that draw from one pool need distinct objects,
//! and a cost frame never counts past its nibbles (328-F4). Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// A permanent with no ability.
const FILL: u16 = 2;
/// "Sacrifice this, sacrifice a permanent: do nothing."
const SELF_AND_ONE: u16 = 10;
/// "Pay 15 life, pay 15 life."
const TWO_LIFE: u16 = 11;
/// "Sacrifice sixteen permanents."
const SIXTEEN: u16 = 12;
/// "Pay 5 life, pay 15 life."
const FIVE_FIFTEEN: u16 = 15;
/// "Sacrifice another, sacrifice another."
const TWO_OTHERS: u16 = 13;
/// "Sacrifice a permanent, sacrifice another."
const ONE_AND_OTHER: u16 = 14;
/// "Pay two energy, pay two energy."
const TWO_ENERGY: u16 = 16;
/// "Pay three energy, pay 15 life."
const ENERGY_THEN_LIFE: u16 = 17;

const fn leg_of(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}

const SELF_AND_ONE_LEGS: [Leg; 2] = [leg_of(leg::SACRIFICE_SELF, 1), leg_of(leg::SACRIFICE, 1)];
const TWO_LIFE_LEGS: [Leg; 2] = [leg_of(leg::LIFE, 15), leg_of(leg::LIFE, 15)];
const FIVE_FIFTEEN_LEGS: [Leg; 2] = [leg_of(leg::LIFE, 5), leg_of(leg::LIFE, 15)];
const TWO_ENERGY_LEGS: [Leg; 2] = [
    leg_of(spell_legs::PAY_ENERGY, 2),
    leg_of(spell_legs::PAY_ENERGY, 2),
];
const ENERGY_THEN_LIFE_LEGS: [Leg; 2] = [leg_of(spell_legs::PAY_ENERGY, 3), leg_of(leg::LIFE, 15)];
const SIXTEEN_LEGS: [Leg; 1] = [leg_of(leg::SACRIFICE, 16)];
const TWO_OTHERS_LEGS: [Leg; 2] = [
    leg_of(leg::SACRIFICE_OTHER, 1),
    leg_of(leg::SACRIFICE_OTHER, 1),
];
const ONE_AND_OTHER_LEGS: [Leg; 2] = [leg_of(leg::SACRIFICE, 1), leg_of(leg::SACRIFICE_OTHER, 1)];

struct Book {
    spell: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        Self { spell }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let costs: &[Leg] = match (card, i) {
            (SELF_AND_ONE, 0) => &SELF_AND_ONE_LEGS,
            (TWO_LIFE, 0) => &TWO_LIFE_LEGS,
            (FIVE_FIFTEEN, 0) => &FIVE_FIFTEEN_LEGS,
            (SIXTEEN, 0) => &SIXTEEN_LEGS,
            (TWO_ENERGY, 0) => &TWO_ENERGY_LEGS,
            (ENERGY_THEN_LIFE, 0) => &ENERGY_THEN_LIFE_LEGS,
            (TWO_OTHERS, 0) => &TWO_OTHERS_LEGS,
            (ONE_AND_OTHER, 0) => &ONE_AND_OTHER_LEGS,
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.spell,
                routine: 50 + card,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [
            SELF_AND_ONE,
            TWO_LIFE,
            FIVE_FIFTEEN,
            SIXTEEN,
            TWO_OTHERS,
            ONE_AND_OTHER,
            TWO_ENERGY,
            ENERGY_THEN_LIFE,
        ]
        .iter()
        .filter_map(|&c| self.ability_of(c, 0))
        .find(|a| a.effect.routine == r)
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

/// The slot of card `k` of `seat`'s permanents.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

impl World {
    /// A started game whose seats each control `cards`, in that order.
    fn new(cards: &[u16], life: i32) -> Self {
        Self::with_energy(cards, life, 0)
    }
    /// As [`World::new`], every seat holding `energy` energy counters.
    fn with_energy(cards: &[u16], life: i32, energy: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for s in 0..4u32 {
            w.g.seats[s as usize].life = life;
            w.g.seats[s as usize].energy = energy;
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, at(s as u8, k as u32), to, Cause::Create)
                        .with_b(u32::from(card) | s << 24);
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
            }
        }
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }
    /// The first priority decision (entry 0 is answered until one is posed).
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    /// The activation codes `d` lists.
    fn activations(&mut self, d: &Decision) -> Vec<u32> {
        let mut v = self.codes(d);
        v.retain(|&c| class_of(c) == class::ACTIVATE);
        v
    }
    fn zone_of(&self, slot: u32) -> u8 {
        self.g.slots[slot as usize].zone
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn activate(slot: u32) -> u32 {
    code(class::ACTIVATE, operand(slot as u16, 0))
}

/// CR 602.2b, 701.21a: sacrificing the source as "this" leaves it no
/// candidate for the other sacrifice leg. With only the source, the ability
/// is not listed; with another permanent it is listed, its cost decision
/// offers that permanent alone, and both are sacrificed (B-F14).
#[test]
fn sacrifice_self_and_one_needs_a_second_permanent() {
    let mut w = World::new(&[SELF_AND_ONE], 20);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(armed.disarm(), 0);
    let seat = d.seat;
    let listed = w.activations(&d);
    assert!(!listed.contains(&activate(at(seat, 0))), "{listed:x?}");

    let mut w = World::new(&[SELF_AND_ONE, FILL], 20);
    let d = w.priority();
    let seat = d.seat;
    let pick = w
        .codes(&d)
        .iter()
        .position(|&c| c == activate(at(seat, 0)))
        .expect("listed with a second permanent") as u16;
    let armed = gx_alloc::check::arm();
    let ask = decision(w.apply(&d, pick));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(ask.kind, DecisionKind::Choose);
    let offered = w.codes(&ask);
    assert_eq!(
        offered,
        vec![code(class::CHOOSE, at(seat, 1) + 16)],
        "the source is no candidate"
    );
    let armed = gx_alloc::check::arm();
    let _ = w.apply(&ask, 0);
    assert_eq!(armed.disarm(), 0);
    let gy = zone::graveyard(usize::from(seat));
    assert_eq!(w.zone_of(at(seat, 0)), gy);
    assert_eq!(w.zone_of(at(seat, 1)), gy);
}

/// CR 119.4, 118.3: two life legs are paid together, so 15 and 15 are not
/// payable at 20 life; at 31 they are, and the seat ends at 1.
#[test]
fn life_legs_sum() {
    let mut w = World::new(&[TWO_LIFE], 20);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(armed.disarm(), 0);
    let listed = w.activations(&d);
    assert!(!listed.contains(&activate(at(d.seat, 0))), "{listed:x?}");

    let mut w = World::new(&[TWO_LIFE], 31);
    let d = w.priority();
    let seat = d.seat;
    let pick = w
        .codes(&d)
        .iter()
        .position(|&c| c == activate(at(seat, 0)))
        .expect("listed at 31 life") as u16;
    let armed = gx_alloc::check::arm();
    let _ = w.apply(&d, pick);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(seat)].life, 1);
}

/// CR 602.2b: two "another" legs draw from one pool: one other permanent
/// pays one leg, not two; with two others the ability is listed. A
/// "permanent" leg beside an "another" leg may use the source (Hall's
/// condition over distinct objects).
#[test]
fn legs_from_one_pool_need_distinct_objects() {
    let mut w = World::new(&[TWO_OTHERS, FILL], 20);
    let d = w.priority();
    let seat = d.seat;
    assert!(!w.activations(&d).contains(&activate(at(seat, 0))));

    let mut w = World::new(&[TWO_OTHERS, FILL, FILL], 20);
    let d = w.priority();
    assert!(w.activations(&d).contains(&activate(at(d.seat, 0))));

    let mut w = World::new(&[ONE_AND_OTHER, FILL], 20);
    let d = w.priority();
    assert!(
        w.activations(&d).contains(&activate(at(d.seat, 0))),
        "the source and the other permanent pay one leg each"
    );
    let mut w = World::new(&[ONE_AND_OTHER], 20);
    let d = w.priority();
    assert!(!w.activations(&d).contains(&activate(at(d.seat, 0))));
}

/// 328-F4: a leg of more than 15 objects does not fit the cost frame's
/// nibble, so it counts its picks in the cost plan's `legs[2]` word: it is
/// listed with the objects to pay it (18 permanents for sixteen), not with too
/// few (15), and never loops.
#[test]
fn a_leg_past_the_frame_nibble_is_listed_only_with_the_objects() {
    for (n, listed_with) in [(18, true), (15, false)] {
        let mut cards = vec![FILL; n];
        cards[0] = SIXTEEN;
        let mut w = World::new(&cards, 20);
        let armed = gx_alloc::check::arm();
        let d = w.priority();
        assert_eq!(armed.disarm(), 0);
        let listed = w.activations(&d);
        assert_eq!(
            listed.contains(&activate(at(d.seat, 0))),
            listed_with,
            "{n} permanents: {listed:x?}"
        );
    }
}

/// CR 602.2, 734.1, 118.3: an activation whose second life leg fails after
/// the first is paid is rolled back by its own mark: the ability leaves the
/// stack, the life comes back, and the seat gets priority again. The life
/// total falls from 20 to 18 after the mark opened (a store write the mark
/// does not hold), so 5 is paid and 15 is not. Joint payability makes this
/// the only way a cost frame meets a failing leg.
#[test]
fn an_activation_whose_second_life_leg_fails_rolls_back() {
    let mut w = World::new(&[FIVE_FIFTEEN], 20);
    let d = w.priority();
    let seat = d.seat;
    assert!(w.activations(&d).contains(&activate(at(seat, 0))));
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        cx.answer(d.frame, 0).unwrap();
        gx_core::control::activate::begin(cx, seat, at(seat, 0) as u16, 0).unwrap();
    });
    w.g.seats[usize::from(seat)].life = 18;
    let p = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.g.seats[usize::from(seat)].life, 18, "the 5 came back");
    assert_eq!(w.g.zone_slots(zone::stack(4)).len(), 0, "off the stack");
}

/// CR 107.14, 118.3, 602.2b: two energy legs sum. With three counters the
/// four-energy ability is not listed; with four it is, and paying it leaves
/// none (an integer count of removed counters, one row).
#[test]
fn energy_legs_sum() {
    let mut w = World::with_energy(&[TWO_ENERGY], 20, 3);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(armed.disarm(), 0);
    assert!(!w.activations(&d).contains(&activate(at(d.seat, 0))));

    let mut w = World::with_energy(&[TWO_ENERGY], 20, 4);
    let d = w.priority();
    let seat = d.seat;
    let pick = w
        .codes(&d)
        .iter()
        .position(|&c| c == activate(at(seat, 0)))
        .expect("listed at four energy") as u16;
    let armed = gx_alloc::check::arm();
    let _ = w.apply(&d, pick);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(seat)].energy, 0);
}

/// CR 107.14, 602.2b, D6 (undo): an activation whose energy leg is paid and
/// whose next leg then fails gives every counter back, and nothing else of the
/// seat's row changes.
#[test]
fn an_activation_whose_leg_after_the_energy_fails_rolls_back() {
    let mut w = World::with_energy(&[ENERGY_THEN_LIFE], 20, 5);
    let d = w.priority();
    let seat = d.seat;
    assert!(w.activations(&d).contains(&activate(at(seat, 0))));
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        cx.answer(d.frame, 0).unwrap();
        gx_core::control::activate::begin(cx, seat, at(seat, 0) as u16, 0).unwrap();
    });
    w.g.seats[usize::from(seat)].life = 10;
    let before = w.g.seats[usize::from(seat)];
    let p = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.g.seats[usize::from(seat)], before, "the row is as it was");
    assert_eq!(w.g.seats[usize::from(seat)].energy, 5, "the three came back");
}
