//! A mana source that makes two or more units of one type, beside a mana source whose `{T}` cost
//! also taps another untapped creature (CR 601.2g, 601.2h, 605.3a, 118.10; #6322): when the
//! two-unit source is the only creature left to tap, the cast listing counts its own units or the
//! other source's unit, never both, and never neither. The two-unit source taps itself only, or
//! taps and sacrifices itself. Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1; // `Book.1` pips
const CAMP: u16 = 2; // land: "{T}: Add {C}" and "{T}, Tap an untapped creature you control: Add {R}"
const DEEP_PIT: u16 = 3; // creature: "{T}, Sacrifice this: Add {B}{B}"
const TWIN: u16 = 4; // creature: "{T}: Add {B}{B}"
const DRUM: u16 = 5; // creature: "{T}, Tap an untapped creature you control: Add {R}"
const BODY: u16 = 6; // vanilla creature
const SPARK: u16 = 7; // creature: "{T}: Add {C}"

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const BB: [u32; 1] = units(2, 2);
const R: [u32; 1] = units(3, 1);
const C: [u32; 1] = units(5, 1);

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

/// The routine, the spell's pips and `flex_mana`.
struct Book([Op; 2], Pips, bool);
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
        if (DEEP_PIT..=SPARK).contains(&c) {
            (f.types, f.power, f.toughness) = (ty::CREATURE, 1, 1);
        } else if c == CAMP {
            f.types = ty::LAND;
        }
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        s.cost = self.1;
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 4 * card + u16::from(i);
        match (card, i) {
            (CAMP, 0) => Some(self.mana(r, &C, &[])),
            (CAMP, 1) => Some(self.mana(r, &R, &TAP_CREATURE)),
            (DEEP_PIT, 0) => Some(self.mana(r, &BB, &SELF)),
            (TWIN, 0) => Some(self.mana(r, &BB, &[])),
            (DRUM, 0) => Some(self.mana(r, &R, &TAP_CREATURE)),
            (SPARK, 0) => Some(self.mana(r, &C, &[])),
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
fn listed(cards: &[u16], pips: Pips, flex: bool) -> bool {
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

/// A spell cost of `b` black, `r` red, `c` colourless and `n` generic pips.
const fn pips(b: u8, r: u8, c: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[2], p[3], p[5], p[GENERIC]) = (b, r, c, n);
    p
}

/// CR 601.2h, 605.3a, 118.10: the two-unit creature makes `{B}{B}`, or is the creature the other
/// source taps for `{R}`; a vanilla creature pays the tap and leaves the `{B}{B}`. In both slot
/// orders, with and without `flex_mana`. A one-unit creature is tapped before it: it gives up
/// one unit, not two. `(battlefield, pips, listed)`.
#[test]
fn a_two_unit_source_is_its_units_or_the_tap_helper_unit_not_both() {
    let mut cases: Vec<(Vec<u16>, Pips, bool)> = Vec::new();
    for two in [DEEP_PIT, TWIN] {
        for (tapper, own) in [(DRUM, 0), (CAMP, 1)] {
            let both = [
                // The other source's {R} alone: the two-unit creature is tapped for its cost.
                (pips(0, 1, 0, 0), true),
                // The two units (and the land's own {C}).
                (pips(2, 0, 0, 0), true),
                (pips(2, 0, own, 0), true),
                (pips(0, 0, 0, 2 + own), true),
                // Both sides together, or more units than either side: never.
                (pips(1, 1, 0, 0), false),
                (pips(0, 1, 0, 1), false),
                (pips(0, 0, 0, 3 + own), false),
            ];
            for (p, want) in both {
                cases.push((vec![two, tapper], p, want));
                cases.push((vec![tapper, two], p, want));
            }
            // A vanilla creature pays the tap.
            cases.push((vec![two, tapper, BODY], pips(2, 1, 0, 0), true));
            cases.push((vec![BODY, tapper, two], pips(2, 1, 0, 0), true));
            cases.push((vec![two, tapper, BODY], pips(2, 1, 0, 1 + own), false));
            // A one-unit creature is tapped first: the two units stay.
            cases.push((vec![two, tapper, SPARK], pips(2, 1, 0, 0), true));
            cases.push((vec![SPARK, tapper, two], pips(2, 1, 0, 0), true));
            cases.push((vec![two, tapper, SPARK], pips(2, 1, 1, 0), false));
        }
    }
    let mut wrong = Vec::new();
    for flex in [false, true] {
        for (cards, pips, want) in &cases {
            if listed(cards, *pips, flex) != *want {
                wrong.push((cards, pips, flex, want));
            }
        }
    }
    assert!(wrong.is_empty(), "(battlefield, pips, flex, want): {wrong:?}");
}
