//! A convoke or improvise candidate that also has a mana use (CR 601.2g, 601.2h, 605.3a,
//! 702.51a, 702.126a; #6407): mana abilities come before the tap that pays, so a use that
//! sacrifices the candidate (its own, or another source's leg) is the candidate's mana or its
//! tap, never both; a use that neither taps nor gives it up comes first and its tap pays after,
//! so it is both. A leg that taps another creature may take one no pip needs, and the one the
//! potential walk chose convokes (#6473). Invented cards only; zero allocations.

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

const SPELL: u16 = 1; // `Book.1` pips; convoke or improvise (`Book.2`)
const MARSH: u16 = 2; // land: "{T}: Add {B}"
const KILN: u16 = 3; // artifact: "{1}, Sacrifice this: Add {B}{B}{B}" (no {T})
const ALTAR: u16 = 4; // artifact: "Sacrifice a creature: Add {C}{C}"
const VOLE: u16 = 5; // green creature, no ability
const IMP: u16 = 6; // colourless creature: "Pay 1 life: Add {C}", once each turn
const WALL: u16 = 7; // green creature: "Put a -0/-1 counter on this: Add {G}", once each turn
const DRYAD: u16 = 8; // green creature: "{T}: Add {G}"
const PLATE: u16 = 9; // artifact, no ability
const TOWER: u16 = 10; // land: "{T}: Add {C}" and "{T}, Sacrifice a creature: Add {B}{B}"
const STOKER: u16 = 11; // creature: "{T}, Sacrifice an artifact: Add {R}{R}"
const LENS: u16 = 12; // artifact: "{T}: Add {C}"
const HAVEN: u16 = 13; // land: "{T}: Add {C}" and "{T}, Tap an untapped creature: Add {B}"
const HUSK: u16 = 14; // colourless creature, no ability
const RELIC: u16 = 15; // artifact: "{T}, Tap an untapped creature: Add {B}"

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
const BB: [u32; 1] = units(2, 2);
const BBB: [u32; 1] = units(2, 3);
const RR: [u32; 1] = units(3, 2);
const G: [u32; 1] = units(4, 1);
const C: [u32; 1] = units(5, 1);
const CC: [u32; 1] = units(5, 2);

const fn plain(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}
const SELF: [Leg; 1] = [plain(leg::SACRIFICE_SELF, 1)];
const LIFE: [Leg; 2] = [plain(leg::LIFE, 1), plain(leg::ONCE_PER_TURN, 1)];
/// A -0/-1 counter (kind 0x76) on the source.
const COUNTER: [Leg; 2] = [
    plain(leg::ADD_COUNTERS_SELF, 1 | 0x76 << 8),
    plain(leg::ONCE_PER_TURN, 1),
];
/// Sacrifice one permanent of card types `types`.
const fn sac(types: u16) -> [Leg; 1] {
    of(leg::SACRIFICE, types)
}
/// A leg of `kind` taking one permanent of card types `types`.
const fn of(kind: u8, types: u16) -> [Leg; 1] {
    let mut f = Filter::ANY;
    let m = (types as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    [Leg { kind, n: 1, filter: f }]
}
const SAC_CREATURE: [Leg; 1] = sac(ty::CREATURE);
const TAP_CREATURE: [Leg; 1] = of(leg::TAP_UNTAPPED, ty::CREATURE);
const SAC_ARTIFACT: [Leg; 1] = sac(ty::ARTIFACT);

/// A cost of `b` black, `g` green and `n` generic pips.
const fn pips(b: u8, g: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[2], p[4], p[GENERIC]) = (b, g, n);
    p
}

/// The tap-pay records: convoke (creatures, any colour or generic), improvise (artifacts,
/// generic).
const CONVOKE: Casting = Casting {
    flags: flag::TAP_PAY,
    pips: [1, 1, 1, 1, 1, 0, 0, 1],
    per_types: ty::CREATURE,
    ..Casting::NONE
};
const IMPROVISE: Casting = Casting {
    flags: flag::TAP_PAY,
    pips: [0, 0, 0, 0, 0, 0, 0, 1],
    per_types: ty::ARTIFACT,
    ..Casting::NONE
};

/// The routine, the spell's pips, its tap-pay record, and whether the program has flexible
/// sources.
struct Book([Op; 2], Pips, [Casting; 2], bool);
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
            VOLE | DRYAD => (f.types, f.colours, f.power, f.toughness) = (ty::CREATURE, 1 << 4, 1, 1),
            WALL => (f.types, f.colours, f.power, f.toughness) = (ty::CREATURE, 1 << 4, 0, 5),
            IMP | STOKER | HUSK => (f.types, f.power, f.toughness) = (ty::CREATURE, 2, 2),
            KILN | ALTAR | PLATE | LENS | RELIC => f.types = ty::ARTIFACT,
            MARSH | TOWER | HAVEN => f.types = ty::LAND,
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
        if c == SPELL && face == 0 {
            &self.2
        } else {
            &[]
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 4 * card + u16::from(i);
        match (card, i) {
            (MARSH, 0) => Some(self.mana(r, true, &B, &[])),
            (KILN, 0) => {
                let mut a = self.mana(r, false, &BBB, &SELF);
                a.cost = pips(0, 0, 1);
                Some(a)
            }
            (ALTAR, 0) => Some(self.mana(r, false, &CC, &SAC_CREATURE)),
            (IMP, 0) => Some(self.mana(r, false, &C, &LIFE)),
            (WALL, 0) => Some(self.mana(r, false, &G, &COUNTER)),
            (DRYAD, 0) => Some(self.mana(r, true, &G, &[])),
            (TOWER | LENS | HAVEN, 0) => Some(self.mana(r, true, &C, &[])),
            (HAVEN, 1) | (RELIC, 0) => Some(self.mana(r, true, &B, &TAP_CREATURE)),
            (TOWER, 1) => Some(self.mana(r, true, &BB, &SAC_CREATURE)),
            (STOKER, 0) => Some(self.mana(r, true, &RR, &SAC_ARTIFACT)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.3,
            ..Features::NONE
        }
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield (in slot order) and
/// seven copies of the spell in hand, is offered the cast (`recs`: the tap-pay record and one
/// more, `Casting::NONE` for none).
fn listed(cards: &[u16], pips: Pips, recs: [Casting; 2], flex: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let mut add = [Op::ZERO; 2];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book(add, pips, recs, flex);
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

/// The cases whose `listed` differs from `want`, with and without flexible sources, in both
/// slot orders. `(battlefield, pips, record, want)`.
fn wrong(cases: &[(Vec<u16>, Pips, Casting, bool)]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    let cases: Vec<_> = cases
        .iter()
        .map(|(c, p, r, w)| (c.clone(), *p, [*r, Casting::NONE], *w))
        .collect();
    wrong_with(&cases)
}

/// [`wrong`] with a second casting record beside the tap-pay one.
fn wrong_with(cases: &[(Vec<u16>, Pips, [Casting; 2], bool)]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    let mut all = cases.to_vec();
    all.extend(cases.iter().map(|(c, p, r, w)| (c.iter().rev().copied().collect(), *p, *r, *w)));
    [false, true]
        .iter()
        .flat_map(|&flex| all.iter().map(move |c| (flex, c)))
        .filter(|(flex, (cards, pips, recs, want))| listed(cards, *pips, *recs, *flex) != *want)
        .map(|(flex, (cards, pips, _, want))| (flex, cards.clone(), *pips, *want))
        .collect()
}

/// CR 601.2g, 601.2h, 702.126a: an artifact whose mana ability sacrifices it without `{T}` pays
/// that ability or its improvise tap, never both: the land pays the ability's `{1}` for three
/// black (three in all), or the land's black and the tap (two).
#[test]
fn an_artifact_sacrificed_for_mana_is_not_also_tapped_for_improvise() {
    let wrong = wrong(&[
        (vec![MARSH, KILN], pips(1, 0, 2), IMPROVISE, true),
        (vec![MARSH, KILN], pips(1, 0, 3), IMPROVISE, false),
        // Another artifact taps beside it.
        (vec![MARSH, KILN, PLATE], pips(1, 0, 3), IMPROVISE, true),
        (vec![MARSH, KILN, PLATE], pips(1, 0, 4), IMPROVISE, false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 601.2h, 702.51a: a creature another source's leg sacrifices for mana is that
/// mana or its convoke tap, never both. One creature: two colourless or its green tap.
#[test]
fn a_creature_sacrificed_for_mana_is_not_also_tapped_for_convoke() {
    let wrong = wrong(&[
        (vec![ALTAR, VOLE], pips(0, 0, 2), CONVOKE, true),
        (vec![ALTAR, VOLE], pips(0, 1, 1), CONVOKE, false),
        (vec![ALTAR, VOLE], pips(0, 0, 3), CONVOKE, false),
        // Two creatures: four colourless, or two and a green tap (three).
        (vec![ALTAR, VOLE, VOLE], pips(0, 0, 4), CONVOKE, true),
        (vec![ALTAR, VOLE, VOLE], pips(0, 1, 3), CONVOKE, false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 601.2h, 702.51a: a creature whose mana ability neither taps it nor gives it up
/// (a life payment, a -0/-1 counter) makes its mana first and then taps for convoke: both
/// count. A `{T}` mana ability stays one or the other.
#[test]
fn a_creature_whose_mana_keeps_it_untapped_also_convokes() {
    let wrong = wrong(&[
        // Life: one colourless, its tap and the other creature's green tap.
        (vec![IMP, VOLE], pips(0, 1, 2), CONVOKE, true),
        (vec![IMP, VOLE], pips(0, 1, 3), CONVOKE, false),
        // Counter: its green, its green tap and the other creature's.
        (vec![WALL, VOLE], pips(0, 3, 0), CONVOKE, true),
        (vec![WALL, VOLE], pips(0, 3, 1), CONVOKE, false),
        // `{T}`: its green or its tap.
        (vec![DRYAD, VOLE], pips(0, 2, 0), CONVOKE, true),
        (vec![DRYAD, VOLE], pips(0, 2, 1), CONVOKE, false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 601.2h, 702.51a, 702.126a: a leg that could sacrifice the candidate need not. A
/// land that sacrifices a creature for two black taps for colourless instead and the creature
/// convokes for green; a creature that sacrifices an artifact for two red takes the artifact
/// that tapped for its own mana, and the other one improvises; an outlet that may take either
/// of two creatures takes one and the other convokes for green.
#[test]
fn a_sacrifice_leg_leaves_the_candidate_that_taps_to_pay() {
    let wrong = wrong(&[
        (vec![TOWER, VOLE], pips(0, 1, 1), CONVOKE, true),
        (vec![TOWER, VOLE], pips(2, 1, 0), CONVOKE, false),
        (vec![TOWER, VOLE], pips(0, 1, 2), CONVOKE, false),
        (vec![STOKER, LENS, PLATE], pips(0, 0, 4), IMPROVISE, true),
        (vec![STOKER, LENS, PLATE], pips(0, 0, 5), IMPROVISE, false),
        (vec![ALTAR, VOLE, VOLE], pips(0, 1, 2), CONVOKE, true),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 601.2h, 702.51a: a land or an artifact whose mana ability taps another untapped
/// creature may tap the one no pip needs, and the green creature convokes for green; a creature
/// it taps does not also convoke (#6473).
#[test]
fn a_helper_taps_the_creature_no_pip_needs_and_the_other_convokes() {
    let wrong = wrong(&[
        (vec![HAVEN, VOLE, HUSK], pips(1, 1, 0), CONVOKE, true),
        (vec![HAVEN, VOLE, HUSK], pips(1, 1, 1), CONVOKE, false),
        (vec![HAVEN, VOLE, VOLE, HUSK], pips(1, 2, 0), CONVOKE, true),
        (vec![HAVEN, VOLE, VOLE, HUSK], pips(1, 2, 1), CONVOKE, false),
        (vec![RELIC, VOLE, HUSK], pips(1, 1, 0), CONVOKE, true),
        (vec![RELIC, VOLE, HUSK], pips(1, 1, 1), CONVOKE, false),
        // One creature: the black or its green tap, beside the land's plain colourless.
        (vec![HAVEN, VOLE], pips(1, 1, 0), CONVOKE, false),
        (vec![HAVEN, VOLE], pips(0, 1, 1), CONVOKE, true),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// A casting record of `flags` with `generic` generic pips and `green` green ones.
const fn record(flags: u32, green: u8, generic: u8) -> Casting {
    Casting {
        flags,
        pips: pips(0, green, generic),
        ..Casting::NONE
    }
}

/// CR 601.2f, 601.2g, 601.2h, 702.51a: the supply a payment counts is chosen against the total
/// cost, not the printed one (#6473). Two green creatures beside an outlet that sacrifices a
/// creature for two colourless: the outlet's two and one green tap, or both green taps. A
/// `{1}{G}{G}` spell that costs `{1}` less totals `{G}{G}`, which only the taps pay; so does a
/// `{G}{G}{G}` one that costs `{G}` less.
#[test]
fn the_supply_is_chosen_against_the_total_cost() {
    let reduce = record(flag::REDUCE, 0, 1);
    let green = record(flag::REDUCE, 1, 0);
    let wrong = wrong_with(&[
        (vec![ALTAR, VOLE, VOLE], pips(0, 2, 1), [CONVOKE, reduce], true),
        (vec![ALTAR, VOLE, VOLE], pips(0, 2, 2), [CONVOKE, reduce], false),
        (vec![ALTAR, VOLE, VOLE], pips(0, 3, 0), [CONVOKE, green], true),
        (vec![ALTAR, VOLE, VOLE], pips(0, 4, 0), [CONVOKE, green], false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 601.2g, 601.2h, 702.51a: more than four candidates (#6473). An outlet sacrifices four
/// colourless creatures for eight colourless and the fifth, green, convokes; a land taps the
/// colourless creature, the fifth no leg took, for black and four green creatures convoke.
#[test]
fn past_four_candidates_each_kind_is_tried() {
    let wrong = wrong(&[
        (vec![ALTAR, HUSK, HUSK, HUSK, HUSK, VOLE], pips(0, 1, 8), CONVOKE, true),
        (vec![ALTAR, HUSK, HUSK, HUSK, HUSK, VOLE], pips(0, 1, 9), CONVOKE, false),
        (vec![HAVEN, VOLE, VOLE, VOLE, VOLE, VOLE, HUSK], pips(1, 5, 0), CONVOKE, true),
        (vec![HAVEN, VOLE, VOLE, VOLE, VOLE, VOLE, HUSK], pips(1, 5, 1), CONVOKE, false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}
