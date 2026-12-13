//! [`known`] against the walk it stands for, on every small board (CR 601.2h,
//! 602.2b, 118.10). Invented cards only.

use core::cell::Cell;

use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, leg, mana_bit};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n2::Scratch;
use gx_state::store::n2;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

use super::{Lost, SLOT_WORDS, known, walk_less};
use crate::control::activate::{Met, try_potential_met};
use crate::control::game::{self, Options, Setup};
use crate::control::{Ctx, Env, StoreRng};
use crate::mana::{self, Supply};

type St = n2::Store;

/// The types bit of a creature, as the book's faces and filters use it.
const CREATURE: u16 = 1 << 3;
/// "`{T}`: add `{G}`."
const LAND: u16 = 2;
/// "`{T}`: add one mana of any colour."
const PRISM: u16 = 3;
/// "`{T}`: add `{G}{G}`."
const ROCK: u16 = 4;
/// "`{T}`, sacrifice this: add one mana of any colour."
const COIN: u16 = 5;
/// "Sacrifice a creature: add one mana of any colour."
const ALTAR: u16 = 6;
/// "`{T}`, tap an untapped creature: add `{R}`."
const TOTEM: u16 = 7;
/// "`{T}`, pay 1 life: add `{B}`."
const THORN: u16 = 8;
/// A creature with no ability.
const BODY: u16 = 9;
/// A creature with "`{T}`: add `{G}`."
const ELF: u16 = 10;
/// "`{T}`: add `{G}`" or "`{T}`: add `{R}{R}`."
const CHOICE: u16 = 11;
/// No creature and no mana ability.
const RELIC: u16 = 12;
const CARDS: [u16; 11] = [
    LAND, PRISM, ROCK, COIN, ALTAR, TOTEM, THORN, BODY, ELF, CHOICE, RELIC,
];

const BASE_SLOT: u16 = 160;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8, n: u8) -> [u32; 1] {
    [unit::word(unit::key(0, ty, unit::GENERIC), n)]
}
const ONE: [[u32; 1]; 5] = [word(0, 1), word(1, 1), word(2, 1), word(3, 1), word(4, 1)];
const GG: [u32; 1] = word(4, 2);
const RR: [u32; 1] = word(3, 2);

const fn creature() -> Filter {
    let mut f = Filter::ANY;
    let (m, c) = ((CREATURE as u128) << pf::sig::TYPES, &mut f.clauses[0]);
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    f
}
const fn one(kind: u8, filter: Filter) -> Leg {
    Leg { kind, n: 1, filter }
}
const LEGS: [Leg; 4] = [
    one(leg::SACRIFICE_SELF, Filter::ANY),
    one(leg::SACRIFICE, creature()),
    one(leg::TAP_UNTAPPED, creature()),
    one(leg::LIFE, Filter::ANY),
];

struct Book {
    add: [Op; 3],
    flex: bool,
}

impl Book {
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let any = ONE.get(usize::from(i));
        let only = |w: &'static [u32; 1]| (i == 0).then_some(w);
        let (tap, word, costs): (bool, &'static [u32; 1], &'static [Leg]) = match card {
            LAND | ELF => (true, only(&ONE[4])?, &[]),
            PRISM => (true, any?, &[]),
            ROCK => (true, only(&GG)?, &[]),
            COIN => (true, any?, &LEGS[0..1]),
            ALTAR => (false, any?, &LEGS[1..2]),
            TOTEM => (true, only(&ONE[3])?, &LEGS[2..3]),
            THORN => (true, only(&ONE[2])?, &LEGS[3..4]),
            CHOICE => (true, [&ONE[4], &RR].get(usize::from(i)).copied()?, &[]),
            _ => return None,
        };
        Some(Ability {
            tap,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: word,
                routine: ROUTINES + 8 * card + u16::from(i),
                ..Spell::EMPTY
            },
            costs,
            ..Ability::default()
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if matches!(card, BODY | ELF) {
                CREATURE
            } else {
                0
            },
            power: 1,
            toughness: 1,
            ..Face::default()
        }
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
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
}

/// What a supply holds, whatever the order it was filled in.
fn held(s: &Supply) -> impl PartialEq + core::fmt::Debug + use<> {
    let mut cells = s.cells.map(|w| if unit::count(w) == 0 { 0 } else { w });
    cells.sort_unstable();
    let mut flex = [(0u16, 0u8, 0u8); mana::FLEX];
    for (i, f) in flex.iter_mut().enumerate().take(usize::from(s.flex.len)) {
        *f = (s.flex.keys[i], s.flex.masks[i], s.flex.counts[i]);
    }
    flex.sort_unstable();
    (cells, flex, s.multi.len, s.units())
}

/// The questions asked and answered without a walk on the board `cards`: each
/// permanent left out as the source of a `{T}`, as one that is sacrificed, and as
/// both.
fn board(cards: &[u16], flex: bool) -> [u32; 2] {
    let (mut g, mut d, mut x) = (St::EMPTY, n2::Derived::ZERO, Scratch::ZERO);
    let mut add = [Op::ZERO; 3];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book { add, flex };
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut x);
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let setup = Setup {
        decks: &[&DECK[..]; 2],
        life: 20,
        format: 0,
    };
    game::start_with(&mut cx, &setup, Options { autopay: false }).unwrap();
    for (k, &card) in cards.iter().enumerate() {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(2), Pos::Bottom);
        let at = u32::from(BASE_SLOT) + k as u32;
        let ev = Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card));
        let o = cx.emit_with(&ev, &[]).unwrap();
        let s = &mut cx.g.slots[usize::from(o.slot)];
        s.set_controller(0);
        s.status &= !gx_state::zone::status::SICK;
    }
    let mut pot = Supply::of([0; unit::CELLS]);
    let mut met = Met::new();
    try_potential_met(&mut cx, 0, &mut pot, &mut met).unwrap();
    let (mut asked, mut told) = (0, 0);
    for k in 0..cards.len() as u16 {
        let slot = BASE_SLOT + k;
        let mut gone: Lost = [0; 2 * SLOT_WORDS];
        gone[usize::from(slot) / 32] = 1 << (slot % 32);
        for (reserved, lost) in [
            (Some(slot), None),
            (None, Some(&gone)),
            (Some(slot), Some(&gone)),
        ] {
            let mut walked = Supply::of([0; unit::CELLS]);
            walk_less(&mut cx, 0, [reserved, None], lost, &mut walked).unwrap();
            let read = Cell::new(false);
            let got = known(&mut cx, 0, (reserved, lost), (&pot, &met), |s| {
                read.set(true);
                assert_eq!(held(s), held(&walked), "{cards:?} {k} {reserved:?}");
                true
            });
            asked += 1;
            if got.unwrap().is_some() {
                told += 1;
                if !read.get() {
                    assert_eq!(held(&pot), held(&walked), "{cards:?} {k} {reserved:?}");
                }
            }
        }
    }
    [asked, told]
}

/// CR 601.2h, 602.2b, 118.10: what is read off the full potential is what the walk
/// without the source finds, on every board of up to three cards; and most questions
/// are answered so.
#[test]
fn what_is_known_is_what_the_walk_finds() {
    for flex in [false, true] {
        let [mut asked, mut told] = [0, 0];
        for a in 0..CARDS.len() {
            for b in a..CARDS.len() {
                for c in b..CARDS.len() {
                    for cards in [[a, b, c], [c, b, a]] {
                        let n = board(&cards.map(|i| CARDS[i]), flex);
                        (asked, told) = (asked + n[0], told + n[1]);
                    }
                }
            }
        }
        // Without flexible sources a source with a choice is left to the walk.
        let least = if flex { 3 } else { 5 };
        assert!(least * told > asked, "{told} of {asked}, flex {flex}");
    }
}

/// CR 701.21a: a permanent that is no mana source and that no mana ability can
/// take is left out without a walk, also beside an ability that takes others.
#[test]
fn a_permanent_no_mana_ability_reads_needs_no_walk() {
    assert_eq!(board(&[RELIC, LAND, PRISM], true)[0], 9);
    let [_, with_relic] = board(&[ALTAR, BODY, RELIC], true);
    let [_, without] = board(&[ALTAR, BODY, BODY], true);
    assert_eq!((with_relic, without), (3, 0));
}
