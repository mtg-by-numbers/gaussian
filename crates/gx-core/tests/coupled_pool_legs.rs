//! A mana ability with a mana cost whose cost also discards a card or sacrifices another
//! permanent (CR 605.1a, 601.2g, 605.3a, 118.3, 118.10; #6245): the cast listing counts it once
//! the rest of the supply pays its mana cost and the hand or the battlefield has what its other
//! cost part takes, alone, fed by another such source, and beside convoke. Invented cards only;
//! zero allocations.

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
const WITCH: u16 = 3; // creature: "{B}, {T}, Discard a card: Add {B}{B}{B}"
const ALTAR: u16 = 4; // artifact: "{B}, {T}, Sacrifice a creature: Add {C}{C}{C}"
const BODY: u16 = 5; // vanilla creature
const PRISM: u16 = 6; // artifact: "{1}, {T}: Add {B}"
const GROVE: u16 = 7; // land: "{T}: Add {G}"
const FLARE: u16 = 8; // creature: "{T}, Sacrifice this: Add {G}"
const KILN: u16 = 9; // creature: "{B}, {T}: Add {B}{B}{B}"

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
const BBB: [u32; 1] = units(2, 3);
const CCC: [u32; 1] = units(5, 3);
const G: [u32; 1] = units(4, 1);

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

const DISCARD: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];

const SAC_CREATURE: [Leg; 1] = [{
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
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

/// The routine, the spell's pips, whether it has convoke, and its convoke record.
struct Book([Op; 2], Pips, bool, [Casting; 1]);
impl Book {
    fn mana(&self, r: u16, (cost, made): (Pips, &'static [u32]), costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs, a.cost) = (true, mana_bit(false, true, false, false), costs, cost);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        match c {
            WITCH | BODY | FLARE | KILN => (f.types, f.power, f.toughness) = (ty::CREATURE, 1, 1),
            ALTAR | PRISM => f.types = ty::ARTIFACT,
            MARSH | GROVE => f.types = ty::LAND,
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
            (MARSH, 0) => Some(self.mana(r, ([0; 8], &B), &[])),
            (WITCH, 0) => Some(self.mana(r, (pips(1, 0), &BBB), &DISCARD)),
            (ALTAR, 0) => Some(self.mana(r, (pips(1, 0), &CCC), &SAC_CREATURE)),
            (PRISM, 0) => Some(self.mana(r, (pips(0, 1), &B), &[])),
            (GROVE, 0) => Some(self.mana(r, ([0; 8], &G), &[])),
            (KILN, 0) => Some(self.mana(r, (pips(1, 0), &BBB), &[])),
            (FLARE, 0) => Some(self.mana(r, ([0; 8], &G), &SELF)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield (in slot order) and
/// seven copies of the spell in hand, is offered the cast.
fn listed(cards: &[u16], pips: Pips, convoke: bool) -> bool {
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
    let book = Book(add, pips, convoke, [rec]);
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

/// CR 605.3a, 601.2g, 118.3: the discarding source and the sacrificing source each add their mana
/// once another source pays their `{B}` and a card or a creature is left to take; never more than
/// they add, never both a source's own mana and the mana of the source that sacrifices it, and a
/// filter feeding the other. Both slot orders. `(battlefield, pips, convoke, listed)`.
#[test]
fn a_filter_that_discards_or_sacrifices_is_counted_once_its_cost_is_paid() {
    let mut cases: Vec<(Vec<u16>, Pips, bool, bool)> = vec![
        // The discarding source: {B} in, {B}{B}{B} out (seven cards in hand, one kept back).
        (vec![MARSH, WITCH], pips(0, 3), false, true),
        (vec![MARSH, WITCH], pips(3, 0), false, true),
        (vec![MARSH, WITCH], pips(0, 4), false, false),
        (vec![MARSH, WITCH], pips(3, 1), false, false),
        (vec![GROVE, WITCH], pips(0, 2), false, false),
        // The sacrificing source: a creature to sacrifice, or nothing.
        (vec![MARSH, ALTAR, BODY], pips(0, 3), false, true),
        (vec![MARSH, ALTAR, BODY], pips(0, 4), false, false),
        (vec![MARSH, ALTAR], pips(0, 3), false, false),
        (vec![MARSH, ALTAR], pips(0, 1), false, true),
        // A creature that sacrifices itself for its own mana is counted once.
        (vec![MARSH, ALTAR, FLARE], pips(0, 2), false, true),
        (vec![MARSH, ALTAR, FLARE], pips(0, 4), false, false),
        // The sacrificed creature is tapped for its own mana first: both count.
        (vec![MARSH, ALTAR, WITCH], pips(0, 3), false, true),
        // A filter feeds the other: {G} into {B}, {B} into {B}{B}{B}.
        (vec![GROVE, PRISM, WITCH], pips(0, 3), false, true),
        (vec![GROVE, PRISM, WITCH], pips(0, 4), false, false),
        // Convoke: the discarding creature taps for the spell or for its mana, never both.
        (vec![MARSH, WITCH, BODY], pips(0, 4), true, true),
        (vec![MARSH, WITCH, BODY], pips(0, 5), true, false),
        (vec![GROVE, PRISM, WITCH, BODY], pips(0, 4), true, true),
        (vec![GROVE, PRISM, WITCH, BODY], pips(0, 5), true, false),
        // The same with a creature whose cost is mana alone: its entry gives up one tap-pay
        // unit, not as many as its word's mask bits read as a count.
        (vec![MARSH, KILN, BODY], pips(0, 4), true, true),
        (vec![MARSH, KILN, BODY], pips(0, 5), true, false),
        // A creature the sacrificing source takes does not also convoke: beside convoke the
        // sacrificing source is not counted (its mana alone still pays without convoke).
        (vec![MARSH, ALTAR, BODY], pips(0, 3), true, true),
        (vec![MARSH, ALTAR, BODY], pips(0, 4), true, false),
        (vec![MARSH, ALTAR, BODY, BODY], pips(0, 3), true, true),
        (vec![MARSH, ALTAR, BODY, BODY], pips(0, 5), true, false),
    ];
    let reversed: Vec<_> = cases
        .iter()
        .map(|(c, p, v, w)| (c.iter().rev().copied().collect(), *p, *v, *w))
        .collect();
    cases.extend(reversed);
    let wrong: Vec<_> = cases
        .iter()
        .filter(|(cards, pips, convoke, want)| listed(cards, *pips, *convoke) != *want)
        .collect();
    assert!(wrong.is_empty(), "(battlefield, pips, convoke, want): {wrong:?}");
}

