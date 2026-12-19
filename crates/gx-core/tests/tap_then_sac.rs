//! A source with a `{T}` mana ability and a "sacrifice this" mana ability without `{T}` (CR
//! 605.3a, 602.2, 601.2g, 701.21a; #6244): it may tap for the first and then be sacrificed for
//! the second, so the cast listing counts both, never more (one tap, one sacrifice), and never
//! the sacrifice beside another leg that sacrifices it or beside its own convoke tap. Invented
//! cards only; zero allocations.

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

const SPELL: u16 = 1; // `Book.1` pips; with `Book.2`, convoke
const MARSH: u16 = 2; // land: "{T}: Add {B}"
const CHARM: u16 = 3; // artifact: "{T}: Add {G}" and "Sacrifice this: Add {G}"
const TOKEN: u16 = 4; // artifact: "Sacrifice this: Add {G}" and "{T}: Add {G}" (other order)
const PYRE: u16 = 5; // artifact: "{T}: Add {G}", "{T}, Sacrifice this: Add {G}{G}", "Sacrifice this: Add {G}"
const IDOL: u16 = 6; // artifact: "{T}: Add {G}", "Sacrifice this: Add {G}", "Sacrifice this: Add {B}"
const FORGE: u16 = 7; // land: "Sacrifice an artifact: Add {C}{C}"
const DRYAD: u16 = 8; // creature: "{T}: Add {G}" and "Sacrifice this: Add {G}"

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
const G: [u32; 1] = units(4, 1);
const GG: [u32; 1] = units(4, 2);
const CC: [u32; 1] = units(5, 2);

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

const SAC_ARTIFACT: [Leg; 1] = [{
    let mut f = Filter::ANY;
    let m = (ty::ARTIFACT as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: f,
    }
}];

/// A cost of `b` black and `n` generic pips.
const fn pips(b: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[2], p[GENERIC]) = (b, n);
    p
}

/// The routine, the spell's pips, whether it has convoke, its convoke record, and whether the
/// program has flexible sources.
struct Book([Op; 2], Pips, bool, [Casting; 1], bool);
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
            DRYAD => (f.types, f.power, f.toughness) = (ty::CREATURE, 1, 1),
            CHARM | TOKEN | PYRE | IDOL => f.types = ty::ARTIFACT,
            MARSH | FORGE => f.types = ty::LAND,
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
        self.2
    }
    fn casting(&self, c: u16, face: u8) -> &[Casting] {
        if self.2 && c == SPELL && face == 0 {
            &self.3
        } else {
            &[]
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 4 * card + u16::from(i);
        match (card, i) {
            (MARSH, 0) => Some(self.mana(r, true, &B, &[])),
            (CHARM | DRYAD | PYRE | IDOL, 0) | (TOKEN, 1) => Some(self.mana(r, true, &G, &[])),
            (CHARM | DRYAD | IDOL, 1) | (TOKEN, 0) | (PYRE, 2) => {
                Some(self.mana(r, false, &G, &SELF))
            }
            (PYRE, 1) => Some(self.mana(r, true, &GG, &SELF)),
            (IDOL, 2) => Some(self.mana(r, false, &B, &SELF)),
            (FORGE, 0) => Some(self.mana(r, false, &CC, &SAC_ARTIFACT)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.4,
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
    let rec = Casting {
        flags: flag::TAP_PAY,
        pips: [1, 1, 1, 1, 1, 0, 0, 1],
        per_types: ty::CREATURE,
        ..Default::default()
    };
    let book = Book(add, pips, convoke, [rec], flex);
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

/// CR 605.3a, 602.2, 701.21a: tap the source for its `{T}` ability, then sacrifice it for the
/// other; one tap and one sacrifice, never two sacrifices, never a `{T}` sacrifice ability and
/// a sacrifice ability together, never its own sacrifice and another leg's (CR 118.3), and
/// never its convoke tap beside both (CR 601.2g, 601.2h, 702.51a). Both slot orders, with and
/// without flexible sources. `(battlefield, pips, convoke, listed)`.
#[test]
fn a_source_taps_for_mana_then_sacrifices_itself_for_more() {
    let mut cases: Vec<(Vec<u16>, Pips, bool, bool)> = vec![
        // One tap and one sacrifice: two units, in either ability order.
        (vec![CHARM], pips(0, 2), false, true),
        (vec![CHARM], pips(0, 3), false, false),
        (vec![TOKEN], pips(0, 2), false, true),
        (vec![TOKEN], pips(0, 3), false, false),
        (vec![MARSH, CHARM], pips(1, 2), false, true),
        (vec![MARSH, CHARM], pips(2, 1), false, false),
        (vec![MARSH, CHARM, TOKEN], pips(1, 4), false, true),
        (vec![MARSH, CHARM, TOKEN], pips(1, 5), false, false),
        // A `{T}` ability that sacrifices it too: its two units or the tap and the sacrifice.
        (vec![PYRE], pips(0, 2), false, true),
        (vec![PYRE], pips(0, 3), false, false),
        // Two sacrifice abilities: one of them, after the tap.
        (vec![IDOL], pips(1, 1), false, true),
        (vec![IDOL], pips(0, 2), false, true),
        (vec![IDOL], pips(1, 2), false, false),
        // Another source's leg sacrifices it: tapped first, then sacrificed once.
        (vec![CHARM, FORGE], pips(0, 2), false, true),
        (vec![CHARM, FORGE], pips(0, 4), false, false),
        // Convoke: it taps for the spell, or taps and is sacrificed for mana.
        (vec![MARSH, DRYAD], pips(0, 3), true, true),
        (vec![MARSH, DRYAD], pips(0, 4), true, false),
    ];
    let reversed: Vec<_> = cases
        .iter()
        .map(|(c, p, v, w)| (c.iter().rev().copied().collect(), *p, *v, *w))
        .collect();
    cases.extend(reversed);
    // The walk counts in slot order: the leg met first takes the artifact (with the source
    // first, its own sacrifice does and the land's leg finds none: fewer, never more).
    cases.push((vec![FORGE, CHARM], pips(0, 3), false, true));
    let wrong: Vec<_> = [false, true]
        .iter()
        .flat_map(|&flex| cases.iter().map(move |c| (flex, c)))
        .filter(|(flex, (cards, pips, convoke, want))| {
            listed(cards, *pips, *convoke, *flex) != *want
        })
        .collect();
    assert!(wrong.is_empty(), "(flex, (battlefield, pips, convoke, want)): {wrong:?}");
}
