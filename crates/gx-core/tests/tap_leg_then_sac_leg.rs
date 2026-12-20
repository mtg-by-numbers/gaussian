//! A creature that one source's leg taps for mana, then another source's leg sacrifices for
//! mana, in one payment (CR 601.2g, 601.2h, 605.3a, 701.21a; #6514): a tapped permanent can
//! still be sacrificed, so the cast listing counts both legs over the one creature. A creature is
//! still tapped once and sacrificed once. Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1; // `Book.1` pips; with `Book.3`, convoke
const HAVEN: u16 = 2; // land: "{T}: Add {C}" and "{T}, Tap an untapped creature: Add {B}"
const ALTAR: u16 = 3; // artifact: "Sacrifice a creature: Add {B}" (no {T})
const HUSK: u16 = 4; // colourless creature, no ability
const SERVANT: u16 = 5; // creature: "{T}, Sacrifice this: Add {C}{C}"
const RELIC: u16 = 6; // artifact: "{T}, Tap an untapped creature: Add {B}"
const LENS: u16 = 7; // land: "{T}: Add {C}"
const SHRINE: u16 = 8; // artifact: "Sacrifice a creature: Add one mana of any colour" (five abilities)

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
/// One unit of each colour, white to green.
const WUBRG: [[u32; 1]; 5] = [units(0, 1), units(1, 1), units(2, 1), units(3, 1), units(4, 1)];
const C: [u32; 1] = units(5, 1);
const CC: [u32; 1] = units(5, 2);

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
/// A leg of `kind` taking one creature.
const fn creature(kind: u8) -> [Leg; 1] {
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    [Leg { kind, n: 1, filter: f }]
}
const SAC_CREATURE: [Leg; 1] = creature(leg::SACRIFICE);
const TAP_CREATURE: [Leg; 1] = creature(leg::TAP_UNTAPPED);

/// A cost of `b` black and `n` generic pips.
const fn pips(b: u8, n: u8) -> Pips {
    blue(0, b, n)
}

/// A cost of `u` blue, `b` black and `n` generic pips.
const fn blue(u: u8, b: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[1], p[2], p[GENERIC]) = (u, b, n);
    p
}

/// Convoke's tap-pay record: a creature pays any colour or generic.
const CONVOKE: [Casting; 1] = [Casting {
    flags: flag::TAP_PAY,
    pips: [1, 1, 1, 1, 1, 0, 0, 1],
    per_types: ty::CREATURE,
    ..Casting::NONE
}];

/// The routine, the spell's pips, whether the program has flexible sources, and whether the
/// spell has convoke.
struct Book([Op; 2], Pips, bool, bool);
impl Book {
    fn mana(&self, r: u16, tap: bool, made: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        match c {
            HUSK | SERVANT => (f.types, f.power, f.toughness) = (ty::CREATURE, 2, 2),
            ALTAR | RELIC | SHRINE => f.types = ty::ARTIFACT,
            HAVEN | LENS => f.types = ty::LAND,
            _ => {}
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
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, face: u8) -> &[Casting] {
        if self.3 && c == SPELL && face == 0 {
            &CONVOKE
        } else {
            &[]
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 4 * card + u16::from(i);
        match (card, i) {
            (HAVEN | LENS, 0) => Some(self.mana(r, true, &C, &[])),
            (HAVEN, 1) | (RELIC, 0) => Some(self.mana(r, true, &B, &TAP_CREATURE)),
            (ALTAR, 0) => Some(self.mana(r, false, &B, &SAC_CREATURE)),
            (SERVANT, 0) => Some(self.mana(r, true, &CC, &SELF)),
            (SHRINE, 0..5) => Some(self.mana(r, false, &WUBRG[usize::from(i)], &SAC_CREATURE)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.2,
            ..Features::NONE
        }
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield (in slot order) and
/// seven copies of the spell in hand, is offered the cast.
fn listed(cards: &[u16], pips: Pips, convoke: bool, flex: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let mut add = [Op::ZERO; 2];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book(add, pips, flex, convoke);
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

type Case = (Vec<u16>, Pips, bool);

/// The cases whose `listed` differs from `want`, with and without flexible sources, in both
/// slot orders, for a spell with convoke when `convoke`. `(flex, battlefield, pips, want)`.
fn wrong_with(convoke: bool, cases: &[Case]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    let mut all = cases.to_vec();
    all.extend(cases.iter().map(|(c, p, w)| (c.iter().rev().copied().collect(), *p, *w)));
    [false, true]
        .iter()
        .flat_map(|&flex| all.iter().map(move |c| (flex, c)))
        .filter(|(flex, (cards, pips, want))| listed(cards, *pips, convoke, *flex) != *want)
        .map(|(flex, (cards, pips, want))| (flex, cards.clone(), *pips, *want))
        .collect()
}

fn wrong(cases: &[Case]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    wrong_with(false, cases)
}

/// CR 601.2g, 605.3a, 701.21a: the land's leg taps the creature for black, then the altar
/// sacrifices the tapped creature for black: two black from one creature. The land's `{T}` pays
/// one of its two abilities, so no third unit.
#[test]
fn a_creature_a_leg_tapped_is_sacrificed_by_another_leg() {
    let wrong = wrong(&[
        (vec![HAVEN, ALTAR, HUSK], pips(2, 0), true),
        (vec![HAVEN, ALTAR, HUSK], pips(2, 1), false),
        (vec![HAVEN, ALTAR, HUSK], pips(3, 0), false),
        (vec![RELIC, ALTAR, HUSK], pips(2, 0), true),
        (vec![RELIC, ALTAR, HUSK], pips(3, 0), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 605.3a, 701.21a, 118.3 (#6514, seed 1768's shape): beside a creature whose own
/// mana ability taps and sacrifices it, the land taps the plain creature, and the altar
/// sacrifices both: three black. Or the creature makes its two colourless and the altar takes
/// the tapped one: two black and two. Never four black.
#[test]
fn the_altar_takes_the_tapped_creature_and_the_self_sacrificing_one() {
    let wrong = wrong(&[
        (vec![HAVEN, ALTAR, HUSK, SERVANT], pips(3, 0), true),
        (vec![HAVEN, ALTAR, HUSK, SERVANT], pips(2, 2), true),
        (vec![HAVEN, ALTAR, HUSK, SERVANT], pips(3, 1), false),
        (vec![HAVEN, ALTAR, HUSK, SERVANT], pips(4, 0), false),
        (vec![HAVEN, ALTAR, SERVANT, HUSK], pips(3, 0), true),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}


/// CR 118.3, 601.2g, 605.3a: the altar and a creature whose own ability taps and sacrifices it
/// for two colourless. The creature makes its own two or feeds the altar one black, never both,
/// whichever of the two the walk reads first. Two altars still take the one creature once.
#[test]
fn a_self_sacrificing_creature_makes_its_own_mana_or_feeds_the_altar() {
    let wrong = wrong(&[
        (vec![ALTAR, SERVANT], pips(1, 0), true),
        (vec![ALTAR, SERVANT], pips(0, 2), true),
        (vec![ALTAR, SERVANT], pips(1, 1), false),
        (vec![ALTAR, SERVANT, SERVANT], pips(2, 0), true),
        (vec![ALTAR, SERVANT, SERVANT], pips(1, 2), true),
        (vec![ALTAR, SERVANT, SERVANT], pips(0, 4), true),
        (vec![ALTAR, SERVANT, SERVANT], pips(1, 3), false),
        (vec![ALTAR, ALTAR, SERVANT], pips(1, 0), true),
        (vec![ALTAR, ALTAR, SERVANT], pips(2, 0), false),
        // A plain creature the altar takes as well, beside a plain land.
        (vec![ALTAR, SERVANT, HUSK], pips(2, 0), true),
        (vec![ALTAR, SERVANT, HUSK, LENS], pips(2, 1), true),
        (vec![ALTAR, SERVANT, HUSK, LENS], pips(1, 3), true),
        (vec![ALTAR, SERVANT, HUSK, LENS], pips(2, 2), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 605.3a, 701.21a (#6514): the land's leg taps the self-sacrificing creature for
/// black, and the altar then sacrifices it, tapped, for black. Or the creature makes its own two
/// colourless and the land its plain colourless. Never both sides.
#[test]
fn a_leg_taps_the_self_sacrificing_creature_and_the_altar_still_takes_it() {
    let wrong = wrong(&[
        (vec![HAVEN, ALTAR, SERVANT], pips(2, 0), true),
        (vec![HAVEN, ALTAR, SERVANT], pips(1, 1), true),
        (vec![HAVEN, ALTAR, SERVANT], pips(0, 3), true),
        (vec![HAVEN, ALTAR, SERVANT], pips(2, 1), false),
        (vec![HAVEN, ALTAR, SERVANT], pips(1, 2), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 601.2h, 702.51a: beside convoke, a creature the altar or its own ability
/// sacrifices is gone before the tap that pays, so it is its own two colourless, the altar's
/// black or one convoke tap, never two of them.
#[test]
fn a_creature_the_altar_may_take_convokes_only_in_its_place() {
    let wrong = wrong_with(
        true,
        &[
            (vec![ALTAR, SERVANT], pips(1, 0), true),
            (vec![ALTAR, SERVANT], pips(0, 2), true),
            (vec![ALTAR, SERVANT], pips(2, 0), false),
            (vec![ALTAR, SERVANT], pips(1, 1), false),
            (vec![ALTAR, SERVANT], pips(0, 3), false),
            (vec![ALTAR, SERVANT, HUSK], pips(2, 0), true),
            (vec![ALTAR, SERVANT, HUSK], pips(1, 2), true),
            (vec![ALTAR, SERVANT, HUSK], pips(0, 3), true),
            (vec![ALTAR, SERVANT, HUSK], pips(2, 1), false),
            (vec![ALTAR, SERVANT, HUSK], pips(0, 4), false),
        ],
    );
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}


/// CR 106.1, 118.3, 605.3a: an outlet whose "any colour" is five abilities of one cost is one
/// choice of colour for each creature it takes, the self-sacrificing one included.
#[test]
fn an_any_colour_outlet_trades_as_one_choice() {
    let wrong = wrong(&[
        (vec![SHRINE, SERVANT, HUSK], blue(1, 1, 0), true),
        (vec![SHRINE, SERVANT, HUSK], blue(1, 0, 2), true),
        (vec![SHRINE, SERVANT, HUSK], blue(1, 1, 1), false),
        (vec![SHRINE, SERVANT, HUSK, LENS], blue(1, 1, 1), true),
        (vec![SHRINE, SERVANT, HUSK, LENS], blue(2, 1, 1), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}
