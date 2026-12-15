//! A mana ability whose cost taps another untapped permanent counts in the
//! mana potential that lists a cast (CR 605.1a, 601.2g, 601.2h, 602.2b; issue
//! #5566). Invented cards only; zero allocations.
//!
//! - "Relay Imp" (creature, `{T}`, tap an untapped permanent you control: add
//!   one mana of any colour)
//! - "Ember Flat" (land, `{T}`: add {R}), "Moss Flat" (land, `{T}`: add {G})

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL_RT: u16 = 7;
/// Invented creature "Relay Imp".
const RELAY_IMP: u16 = 2;
/// Invented land "Ember Flat".
const EMBER_FLAT: u16 = 3;
/// Invented land "Moss Flat".
const MOSS_FLAT: u16 = 4;

const fn word(colour: u8) -> u32 {
    mana::word(mana::key(0, colour, mana::GENERIC), 1)
}
const COLS: [[u32; 1]; 5] = [[word(0)], [word(1)], [word(2)], [word(3)], [word(4)]];
const DECK: [u16; 20] = [1; 20];

/// "Tap an untapped permanent you control".
const TAP_ANY: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 1,
    filter: Filter::ANY,
}];

/// `{1}{R}{R}`.
const COST_1RR: Pips = {
    let mut p = [0u8; 8];
    p[GENERIC] = 1;
    p[3] = 2;
    p
};

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: Pips,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add, cost }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL_RT,
            ..Spell::EMPTY
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (col, costs): (usize, &'static [Leg]) = match (card, i) {
            (RELAY_IMP, 0..=4) => (usize::from(i), &TAP_ANY),
            (EMBER_FLAT, 0) => (3, &[]),
            (MOSS_FLAT, 0) => (4, &[]),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: COLS.get(col)?,
                routine: 20 + 8 * card + u16::from(i),
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let card_types = match card {
            RELAY_IMP => types::CREATURE,
            EMBER_FLAT | MOSS_FLAT => types::LAND,
            1 => types::INSTANT,
            _ => 0,
        };
        let (power, toughness) = if card_types & types::CREATURE != 0 {
            (1, 1)
        } else {
            (0, 0)
        };
        Face {
            types: card_types,
            power,
            toughness,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_RT).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(20)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seats each control `cards`, in that order from
    /// slot `300 + 4 * seat`.
    fn new(cost: Pips, autopay: bool, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let at = 300 + 4 * s + k as u32;
                    let ev = Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
                w.g.slots[o.slot as usize].status &= !status::SICK;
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

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// The first priority decision of the game: whether a cast is listed there.
fn first_priority(w: &mut World) -> Decision {
    let mut o = w.step();
    for _ in 0..2000 {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            return d;
        }
        o = w.apply(&d, 0);
    }
    panic!("no priority");
}

/// CR 605.1a, 601.2g, 602.2b: an untapped land of each kind, two more of the
/// other, and a creature that taps another permanent as part of its mana
/// ability's cost. `{1}{R}{R}` is payable: the creature and a Moss Flat make
/// `{R}`, Ember Flat `{R}`, the other Moss Flat `{1}`.
#[test]
fn a_mana_ability_that_taps_another_permanent_is_counted() {
    let mut w = World::new(COST_1RR, false, &[RELAY_IMP, EMBER_FLAT, MOSS_FLAT, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = first_priority(&mut w);
    let listed = w.find(&d, class::CAST).is_some();
    assert_eq!(armed.disarm(), 0);
    assert!(listed, "{{1}}{{R}}{{R}} must be listed");
}

/// The same board is short of `{1}{R}{R}` without the creature: one `{R}` only.
#[test]
fn without_the_creature_the_cast_is_not_listed() {
    let mut w = World::new(COST_1RR, false, &[EMBER_FLAT, MOSS_FLAT, MOSS_FLAT]);
    let d = first_priority(&mut w);
    assert!(w.find(&d, class::CAST).is_none());
}

/// The creature taps one other permanent, so with only the creature and one
/// land there is no second mana: `{1}{R}{R}` stays unlisted.
#[test]
fn the_tapped_permanent_is_not_counted_twice() {
    let mut w = World::new(COST_1RR, false, &[RELAY_IMP, EMBER_FLAT]);
    let d = first_priority(&mut w);
    assert!(w.find(&d, class::CAST).is_none());
}
