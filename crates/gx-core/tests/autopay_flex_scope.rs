//! Automatic payment when the program has flexible mana sources, for a seat
//! that controls none or that also controls an untried non-unit multi-ability
//! source (05 "Automatic payment"; CR 601.2g, 601.2h, 605.3a).
//!
//! Invented cards only:
//! - `FLEX_RG`: `{T}: add {R}`; `{T}: add {G}` (one flexible unit)
//! - `FLEX_WU`: `{T}: add {W}`; `{T}: add {U}` (one flexible unit)
//! - `MULTI_RR_G`: `{T}: add {R}{R}`; `{T}: add {G}` (non-unit first ability)
//! - `SINGLE_RR`: `{T}: add {R}{R}` (one mechanical ability only)
//!
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
/// Flexible source: `{T}: add {R}`; `{T}: add {G}`.
const FLEX_RG: u16 = 2;
/// Flexible source: `{T}: add {W}`; `{T}: add {U}`.
const FLEX_WU: u16 = 3;
/// Non-unit multi-ability source: `{T}: add {R}{R}`; `{T}: add {G}`.
const MULTI_RR_G: u16 = 4;
/// Single-ability non-unit source: `{T}: add {R}{R}`.
const SINGLE_RR: u16 = 5;

const WHITE: u32 = mana::word(mana::key(0, 0, mana::GENERIC), 1);
const BLUE: u32 = mana::word(mana::key(0, 1, mana::GENERIC), 1);
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const TWO_RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 2);

const KW: [u32; 1] = [WHITE];
const KU: [u32; 1] = [BLUE];
const KR: [u32; 1] = [RED];
const KG: [u32; 1] = [GREEN];
const KRR: [u32; 1] = [TWO_RED];

/// `{G}`.
const COST_G: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
/// `{W}{G}`.
const COST_WG: Pips = [1, 0, 0, 0, 1, 0, 0, 0];
/// `{W}{R}{G}`.
const COST_WRG: Pips = [1, 0, 0, 1, 1, 0, 0, 0];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: Pips,
    flex: bool,
}

impl Book {
    fn new(cost: Pips, flex: bool) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self {
            spell,
            add,
            cost,
            flex,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (consts, routine): (&[u32], u16) = match (card, i) {
            (FLEX_RG, 0) => (&KR, 20),
            (FLEX_RG, 1) => (&KG, 21),
            (FLEX_WU, 0) => (&KW, 22),
            (FLEX_WU, 1) => (&KU, 23),
            (MULTI_RR_G, 0) => (&KRR, 24),
            (MULTI_RR_G, 1) => (&KG, 25),
            (SINGLE_RR, 0) => (&KRR, 26),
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
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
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
        (r == SPELL).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [FLEX_RG, FLEX_WU, MULTI_RR_G, SINGLE_RR]
            .iter()
            .flat_map(|&c| (0..2).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
}

const DECK: [u16; 20] = [1; 20];

fn src(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seat 0 controls `cards` from slot 300.
    fn new(cost: Pips, flex: bool, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost, flex),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        for (k, &card) in cards.iter().enumerate() {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, src(0, k as u32), to, Cause::Create)
                    .with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(0);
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
}

/// CR 601.2g, 605.3a: when `Program::features().flex_mana` is true (the program
/// contains a flexible card) but the seat under test controls only a
/// two-ability non-unit source whose second ability pays `{G}`, `flex_step`
/// must not return `Auto::Ask`; the greedy rule runs and activates ability 1.
#[test]
fn seat_without_flex_sources_uses_greedy_when_program_has_flex_mana() {
    let mut with_flex = World::new(COST_G, true, &[MULTI_RR_G]);
    let mut no_flex = World::new(COST_G, false, &[MULTI_RR_G]);
    assert!(with_flex.book.features().flex_mana);
    let armed = gx_alloc::check::arm();
    let got = with_flex.with(|cx| autopay::next(cx, 0, &COST_G));
    let expected = no_flex.with(|cx| autopay::next(cx, 0, &COST_G));
    let allocs = armed.disarm();
    assert_eq!(got, Auto::Activate(src(0, 0) as u16, 1));
    assert_eq!(got, expected, "agrees with the greedy rule");
    assert_eq!(allocs, 0);
}

/// CR 601.2g, 601.2h, 605.3a: when the seat controls both a flexible source
/// and an untried non-unit multi-ability source and `plan_flex` fails,
/// `flex_step` falls back to the greedy rule instead of returning `Auto::Ask`.
#[test]
fn seat_with_flex_and_untried_non_unit_source_falls_back_to_greedy() {
    let mut w_g = World::new(COST_G, true, &[FLEX_WU, MULTI_RR_G]);
    let mut w_wg = World::new(COST_WG, true, &[FLEX_WU, MULTI_RR_G]);
    let armed = gx_alloc::check::arm();
    let got_g = w_g.with(|cx| autopay::next(cx, 0, &COST_G));
    let got_wg = w_wg.with(|cx| autopay::next(cx, 0, &COST_WG));
    let allocs = armed.disarm();
    assert_eq!(
        got_g,
        Auto::Activate(src(0, 1) as u16, 1),
        "activates the non-unit source's second ability for {{G}}"
    );
    assert_eq!(
        got_wg,
        Auto::Activate(src(0, 0) as u16, 0),
        "pairs the flexible source with the non-unit source for {{W}}{{G}}"
    );
    assert_eq!(allocs, 0);
}

/// CR 601.2g, 605.3a: when `plan_flex` fails and no untried multi-ability
/// source remains (only flexible sources and single-ability sources),
/// `flex_step` still returns `Auto::Ask`.
#[test]
fn flex_step_still_asks_when_no_untried_source_remains() {
    let mut w_single = World::new(COST_G, true, &[FLEX_WU, SINGLE_RR]);
    let mut w_hall = World::new(COST_WRG, true, &[FLEX_RG, FLEX_WU, FLEX_WU]);
    let armed = gx_alloc::check::arm();
    let got_single = w_single.with(|cx| autopay::next(cx, 0, &COST_G));
    let got_hall = w_hall.with(|cx| autopay::next(cx, 0, &COST_WRG));
    let allocs = armed.disarm();
    assert_eq!(got_single, Auto::Ask);
    assert_eq!(got_hall, Auto::Ask);
    assert_eq!(allocs, 0);
}
