//! A tapped mana source's `{T}` abilities are skipped before any decode
//! (05 "Mana potential"; CR 602.5a, 605.3a): a seat with eight tapped mana
//! permanents and one untapped lists, pools and pays exactly as it would
//! with the untapped one alone. Invented cards; four seats; every run is
//! armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::potential;
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
/// "Ember Moss": `{T}`: add `{R}`; `{T}`: add `{G}`.
const DUAL: u16 = 4;
/// "Ember Stone": `{T}`: add `{R}`.
const STONE: u16 = 2;
/// "Moss Stone": `{T}`: add `{G}`.
const MOSS: u16 = 5;
/// "Ember Charm": `{T}`: add `{R}` and gain 1 life (a side effect).
const CHARM: u16 = 6;
/// "Blood Stone": `{T}`, pay 15 life, pay 15 life: add `{R}` (two cost
/// parts past `{T}`; at 20 life they are not payable together, CR 118.3,
/// 602.2b, so the window never offers it).
const BLOOD: u16 = 8;
const LIFE_15: Leg = Leg {
    kind: leg::LIFE,
    n: 15,
    filter: Filter::ANY,
};
const BLOOD_LEGS: [Leg; 2] = [LIFE_15, LIFE_15];
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KR: [u32; 1] = [RED];
const KG: [u32; 1] = [GREEN];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    charm: [Op; 4],
    /// The spell's cost (the tests change it).
    cost: [u8; 8],
}

impl Book {
    fn new(cost: [u8; 8]) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut charm = [Op::ZERO; 4];
        assemble(
            "ADD_MANA ctx.controller, k0\nGAIN_LIFE ctx.controller, #1\nRET",
            &mut charm,
        )
        .unwrap();
        Self {
            spell,
            add,
            charm,
            cost,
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
        let (ops, consts, routine): (&[Op], &[u32], u16) = match (card, i) {
            (STONE, 0) | (DUAL, 0) => (&self.add, &KR, 20 + 2 * card),
            (MOSS, 0) | (DUAL, 1) => (&self.add, &KG, 21 + 2 * card),
            (CHARM, 0) => (&self.charm, &KR, 40),
            (BLOOD, 0) => (&self.add, &KR, 42),
            _ => return None,
        };
        let costs: &[Leg] = if card == BLOOD { &BLOOD_LEGS } else { &[] };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                routine,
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
        [DUAL, STONE, MOSS, CHARM, BLOOD]
            .iter()
            .flat_map(|&c| (0..2).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
    }
}

const DECK: [u16; 20] = [1; 20];
/// {1}.
const ONE: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seats each control `cards`, in that order from
    /// slot 300 + 4 x seat.
    fn new(cost: [u8; 8], autopay: bool, cards: &[u16]) -> Self {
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
                    let at = 300 + 12 * s + k as u32;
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
    /// Answers entry 0 until a priority decision with a cast in it.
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

/// The slot of card `k` of `seat`'s sources.
fn src(seat: u8, k: u32) -> u32 {
    300 + 12 * u32::from(seat) + k
}

/// Eight tapped "Ember Stone"s (slots 0 to 7) and one untapped "Moss Stone"
/// (slot 8) per seat: the potential is the one green unit, the rule's step
/// is the moss stone, and the cast of `{1}` is paid by it alone.
#[test]
fn eight_tapped_sources_and_one_untapped_pay_as_before() {
    let mut cards = [STONE; 9];
    cards[8] = MOSS;
    let mut w = World::new(ONE, true, &cards);
    let d = w.until_cast();
    let armed = gx_alloc::check::arm();
    let me = d.seat;
    for s in 0..4u8 {
        for k in 0..8 {
            w.g.slots[src(s, k) as usize].status |= status::TAPPED;
        }
    }
    // The taps are written behind the posed list's back, and the list
    // shrinks: forget it (04 "Flow") and find the cast in this state's list.
    gx_core::legal::clear_tag(&mut w.x.legal_tag);
    let at = w.find(&d, class::CAST).unwrap();
    let pot = w.with(|cx| potential(cx, me));
    let first = w.with(|cx| autopay::next(cx, me, &ONE));
    let p = decision(w.apply(&d, at));
    let allocs = armed.disarm();
    assert!(pot.cells.contains(&GREEN) && !pot.cells.contains(&RED));
    assert_eq!(pot.flex.len, 0);
    assert_eq!(first, Auto::Activate(src(me, 8) as u16, 0));
    assert_eq!(p.kind, DecisionKind::Priority, "paid with no window");
    assert!(w.tapped(src(me, 8)));
    assert_eq!(w.pool_units(usize::from(me)), 0);
    assert_eq!(allocs, 0);
}
