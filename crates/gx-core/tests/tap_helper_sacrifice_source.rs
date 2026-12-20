//! A creature whose mana ability taps and sacrifices itself, beside a mana source whose cost taps
//! another untapped creature (CR 601.2g, 601.2h, 118.3, 118.10; #6241): the cast listing counts
//! the creature as its own mana or as the creature the other source taps, never both. Tapped for
//! the other source, it still lets that source make its mana. Invented cards only; zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1; // `Book.1` black and red pips
const PIT: u16 = 2; // creature: "{T}, Sacrifice this: Add {B}"
const DEEP_PIT: u16 = 3; // creature: "{T}, Sacrifice this: Add {B}{B}"
const DRUM: u16 = 4; // creature: "{T}, Tap an untapped creature you control: Add {R}"
const BODY: u16 = 5; // vanilla creature

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
const BB: [u32; 1] = units(2, 2);
const R: [u32; 1] = units(3, 1);

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const TAP_CREATURE: [Leg; 1] = [{
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg {
        kind: leg::TAP_UNTAPPED,
        n: 1,
        filter: f,
    }
}];

/// The routine, the spell's `(black, red)` pips and `flex_mana`.
struct Book([Op; 2], (u8, u8), bool);
impl Book {
    fn mana(&self, r: u16, made: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (true, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        if (PIT..=BODY).contains(&c) {
            (f.types, f.power, f.toughness, f.name) = (ty::CREATURE, 1, 1, u32::from(c));
        }
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost[2], s.cost[3]) = self.1;
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + card;
        match (card, i) {
            (PIT, 0) => Some(self.mana(r, &B, &SELF)),
            (DEEP_PIT, 0) => Some(self.mana(r, &BB, &SELF)),
            (DRUM, 0) => Some(self.mana(r, &R, &TAP_CREATURE)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        let mut f = Features::NONE;
        f.flex_mana = self.2;
        f
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield (in slot order) and
/// the spell in hand, is offered the cast.
fn listed(cards: &[u16], pips: (u8, u8), flex: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let mut add = [Op::ZERO; 2];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book(add, pips, flex);
    let decks = [&[SPELL; 20][..]; 4];
    g.set_rng(&Xoshiro256::from_seed(5));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let (b, id) = (cx.batch().unwrap(), 300 + 32 * s + k as u32);
                let ev = Event::zone_move(b, id, bf, Cause::Create).with_b(u32::from(card));
                let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
                sl.set_controller(s as u8);
            }
        }
    }
    let armed = gx_alloc::check::arm();
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else {
            panic!("{o:?}")
        };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let hit = (0..dec.count).any(|i| {
        class_of(legal::nth(&mut cx, f, k, i.into()).unwrap()) == class::CAST
    });
    assert_eq!(armed.disarm(), 0);
    hit
}

/// CR 601.2h, 118.3, 118.10: a creature that taps and sacrifices itself for mana is that mana or
/// the creature another source taps for its cost, in either slot order; a third creature pays
/// the tap. `(battlefield, (black, red) pips, listed)`.
#[test]
fn a_tap_and_sacrifice_source_is_its_mana_or_a_tap_helper_not_both() {
    let cases: &[(&[u16], (u8, u8), bool)] = &[
        (&[PIT, DRUM], (1, 1), false),
        (&[DRUM, PIT], (1, 1), false),
        (&[DEEP_PIT, DRUM], (1, 1), false),
        (&[DRUM, DEEP_PIT], (1, 1), false),
        (&[PIT, DRUM, BODY], (1, 1), true),
        (&[BODY, DRUM, PIT], (1, 1), true),
        (&[PIT, DRUM], (1, 0), true),
        (&[PIT, DRUM], (0, 1), true),
        (&[DRUM, PIT], (0, 1), true),
        (&[DEEP_PIT, DRUM], (2, 0), true),
        (&[PIT, DRUM], (2, 0), false),
    ];
    let mut wrong = Vec::new();
    for flex in [false, true] {
        for &(cards, pips, want) in cases {
            if listed(cards, pips, flex) != want {
                wrong.push((cards, pips, flex, want));
            }
        }
    }
    assert!(wrong.is_empty(), "(battlefield, pips, flex, want): {wrong:?}");
}
