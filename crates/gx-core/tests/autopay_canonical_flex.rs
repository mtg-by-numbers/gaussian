//! Automatic payment follows the canonical payment planner when the program
//! has flexible mana sources (D-XPAR1; CR 601.2g, 601.2h, 605.3a): the
//! flexible step is only the fallback.
//!
//! Exercises `gx_core::control::cast::autopay::next` and automatic cast
//! payment over invented cards:
//! - "Bloom Mage" (creature, `{T}: add {W}`; `{T}: add {G}`)
//! - "Bloom Flat" (land, `{T}: add {W}`; `{T}: add {G}`)
//! - "Moss Flat" (land, `{T}: add {G}`)
//! - "Tide Flat" (land, `{T}: add {W}`; `{T}: add {U}`)
//!
//! The program reports flexible mana (`features().flex_mana`). Every run is armed:
//! zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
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
/// Invented creature "Bloom Mage": `{T}: add {W}`; `{T}: add {G}`.
const BLOOM_MAGE: u16 = 2;
/// Invented land "Bloom Flat": `{T}: add {W}`; `{T}: add {G}`.
const BLOOM_FLAT: u16 = 3;
/// Invented land "Moss Flat": `{T}: add {G}`.
const MOSS_FLAT: u16 = 4;
/// Invented land "Tide Flat": `{T}: add {W}`; `{T}: add {U}`.
const TIDE_FLAT: u16 = 5;

const WHITE: u32 = mana::word(mana::key(0, 0, mana::GENERIC), 1);
const BLUE: u32 = mana::word(mana::key(0, 1, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KW: [u32; 1] = [WHITE];
const KU: [u32; 1] = [BLUE];
const KG: [u32; 1] = [GREEN];

const DECK: [u16; 20] = [1; 20];
/// `{G}`.
const COST_G: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
/// `{W}{G}`.
const COST_WG: Pips = [1, 0, 0, 0, 1, 0, 0, 0];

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
        let (consts, routine): (&[u32], u16) = match (card, i) {
            (BLOOM_MAGE, 0) => (&KW, 20),
            (BLOOM_MAGE, 1) => (&KG, 21),
            (BLOOM_FLAT, 0) => (&KW, 22),
            (BLOOM_FLAT, 1) => (&KG, 23),
            (MOSS_FLAT, 0) => (&KG, 24),
            (TIDE_FLAT, 0) => (&KW, 25),
            (TIDE_FLAT, 1) => (&KU, 26),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let card_types = match card {
            BLOOM_MAGE => types::CREATURE,
            BLOOM_FLAT | MOSS_FLAT | TIDE_FLAT => types::LAND,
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
        [BLOOM_MAGE, BLOOM_FLAT, MOSS_FLAT, TIDE_FLAT]
            .iter()
            .flat_map(|&c| (0..2).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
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

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.find(&d, class::CAST).is_some() {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn src(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

/// (CR 601.2g, 601.2h, 605.3a; D-XPAR1): Bloom Mage (creature, `{W}/{G}`)
/// at the lower slot and Bloom Flat (land, `{W}/{G}`) at the higher slot,
/// cost `{G}`. The canonical rule taps the land (fewest creature sources)
/// with its `{G}` ability, even though the program has flexible sources.
#[test]
fn a_flexible_land_is_tapped_before_a_flexible_creature() {
    let mut w = World::new(COST_G, true, &[BLOOM_MAGE, BLOOM_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let pick = w.with(|cx| autopay::next(cx, seat, &COST_G));
    let allocs = armed.disarm();
    assert_eq!(
        pick,
        Auto::Activate(src(seat, 1) as u16, 1),
        "Bloom Flat's {{G}} ability beats lower-slot Bloom Mage"
    );
    assert_eq!(allocs, 0);
}

/// (CR 601.2g, 601.2h, 605.3a; D-XPAR1): Moss Flat (fixed `{G}`) at the lower
/// slot and Tide Flat (`{W}/{U}`) at the higher slot, cost `{W}{G}`. Both are
/// in the plan; the lowest slot of the plan, Moss Flat, is activated first.
#[test]
fn the_lowest_slot_of_the_plan_is_activated_first_with_flexible_sources() {
    let mut w = World::new(COST_WG, true, &[MOSS_FLAT, TIDE_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let pick = w.with(|cx| autopay::next(cx, seat, &COST_WG));
    let allocs = armed.disarm();
    assert_eq!(
        pick,
        Auto::Activate(src(seat, 0) as u16, 0),
        "Moss Flat (lowest slot of the plan) is activated first"
    );
    assert_eq!(allocs, 0);
}

/// (CR 601.2g, 601.2h, 605.3a; D-XPAR1): a full automatic cast of a `{G}`
/// spell with Bloom Mage and Bloom Flat taps only the land.
#[test]
fn a_cast_with_flexible_sources_pays_canonically() {
    let mut w = World::new(COST_G, true, &[BLOOM_MAGE, BLOOM_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let cast = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(!w.tapped(src(seat, 0)), "Bloom Mage stays untapped");
    assert!(w.tapped(src(seat, 1)), "Bloom Flat is tapped");
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}
