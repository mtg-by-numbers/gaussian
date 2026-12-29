//! Chosen battlefield-sacrifice mana abilities in mana potential (CR 605.1a, 601.2g,
//! 602.2b, 118.10, 302.6, 701.21a; #3768). Invented cards only; zero allocations.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types as ty;
use gx_core::control::{
    Ctx, DecisionKind, Env, Outcome, StoreRng, activate::operand, apply, game, step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::filter::{self as pf, Filter, Subtypes};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SICK: u16 = 0x8000;
const SUB_KIN: u16 = 41;
const SUB_NONE: u16 = 42;
const SPELL: u16 = 1;
const SAC_KIN: u16 = 2; // "Sacrifice a KIN: Add {R}"
const SAC_MISS: u16 = 3; // "Sacrifice a NONE: Add {R}"
const SAC_OTHER: u16 = 4; // "Sacrifice another KIN: Add {R}"
const DUAL: u16 = 5; // "{T}: Add {G}" & "Sacrifice a KIN: Add {R}"
const SELF_DRAW: u16 = 6; // "Sac a creature: Add {R}" & "{R}, Sac this: RET"
const BODY: u16 = 7; // vanilla KIN creature
const TREASURE: u16 = 8; // Artifact creature: "{T}, Sac this: Add any"
const TAP_ANY: u16 = 9; // Artifact: "{T}, Sac a KIN: Add any"
const ALTAR_ANY: u16 = 10; // Artifact: "Sac a creature: Add any"

const fn w(t: u8) -> u32 {
    mana::word(mana::key(0, t, mana::GENERIC), 1)
}
const COLS: [[u32; 1]; 5] = [[w(0)], [w(1)], [w(2)], [w(3)], [w(4)]];

const fn leg_of(kind: u8, sub: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if sub != 0 {
        let a = &mut f.atoms[0];
        (a.kind, a.cmp, a.value, a.clauses, f.atoms_n) =
            (pf::atom::SUBTYPE, pf::cmp::EQ, sub as i16, 0xff, 1);
        f = f.with_needs();
    } else if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg {
        kind,
        n: 1,
        filter: f,
    }
}
const LEGS: [Leg; 5] = [
    leg_of(leg::SACRIFICE, SUB_KIN, 0),
    leg_of(leg::SACRIFICE, SUB_NONE, 0),
    leg_of(leg::SACRIFICE_OTHER, SUB_KIN, 0),
    leg_of(leg::SACRIFICE_SELF, 0, 0),
    leg_of(leg::SACRIFICE, 0, ty::CREATURE),
];

/// The routine, the spell's cost, `flex_mana`, and how often a filter read a
/// card's subtypes.
struct Book([Op; 2], Pips, bool, Cell<u32>);
impl Book {
    fn mana(&self, r: u16, tap: bool, col: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, COLS.get(col)?, r);
        Some(a)
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            2..=7 => ty::CREATURE,
            TREASURE => ty::CREATURE | ty::ARTIFACT,
            TAP_ANY | ALTAR_ANY => ty::ARTIFACT,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn subtypes(&self, c: u16, _: u8) -> Subtypes {
        self.3.set(self.3.get() + 1);
        [[0; gx_prog::filter::SUBTYPE_CELLS], [SUB_KIN, 0, 0, 0, 0, 0]][usize::from((2..=7).contains(&c))]
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.1, &self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (r, c) = (100 + 8 * card + u16::from(i), usize::from(i));
        match (card, i) {
            (SAC_KIN, 0) | (DUAL, 1) => self.mana(r, false, 3, &LEGS[0..1]),
            (SAC_MISS, 0) => self.mana(r, false, 3, &LEGS[1..2]),
            (SAC_OTHER, 0) => self.mana(r, false, 3, &LEGS[2..3]),
            (DUAL, 0) => self.mana(r, true, 4, &[]),
            (TREASURE, 0..=4) => self.mana(r, true, c, &LEGS[3..4]),
            (TAP_ANY, 0..=4) => self.mana(r, true, c, &LEGS[0..1]),
            (ALTAR_ANY, 0..=4) => self.mana(r, false, c, &LEGS[4..5]),
            (SELF_DRAW, 0) => self.mana(r, false, 3, &LEGS[4..5]),
            (SELF_DRAW, 1) => {
                let mut a = Ability::default();
                (a.cost[3], a.costs, a.effect.ops, a.effect.routine) =
                    (1, &LEGS[3..4], &self.0[1..], r);
                Some(a)
            }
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
fn check(cards: &[u16], pips: [u8; 4], flex: bool, act: bool) -> bool {
    listed(cards, pips, flex, act).0
}

/// [`check`], and how often the decision and its list read a card's subtypes.
fn listed(cards: &[u16], [w, u, r, gr]: [u8; 4], flex: bool, act: bool) -> (bool, u32) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book(add, [w, u, 0, r, gr, 0, 0, 0], flex, Cell::new(0));
    let decks = [&[SPELL; 20][..]; 4];
    g.set_rng(&Xoshiro256::from_seed(5));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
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
            for (k, &raw) in cards.iter().enumerate() {
                let (b, id) = (cx.batch().unwrap(), 300 + 32 * s + k as u32);
                let ev = Event::zone_move(b, id, bf, Cause::Create).with_b(u32::from(raw & !SICK));
                let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
                sl.set_controller(s as u8);
                sl.status |= status::SICK * u16::from(raw & SICK != 0);
            }
        }
    }
    book.3.set(0);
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
    let want = code(class::ACTIVATE, operand(300 + 32 * u16::from(dec.seat), 1));
    let hit = (0..dec.count).any(|i| {
        let c = legal::nth(&mut cx, f, k, i.into()).unwrap();
        (act && c == want) || (!act && class_of(c) == class::CAST)
    });
    assert_eq!(armed.disarm(), 0);
    (hit, book.3.get())
}

#[test]
fn chosen_sacrifice_potential_rules() {
    let (sk, bd) = (SAC_KIN | SICK, BODY | SICK);
    for flex in [false, true] {
        assert!(check(&[sk], [0, 0, 1, 0], flex, false));
        assert!(!check(&[SAC_MISS | SICK], [0, 0, 1, 0], flex, false));
        assert!(check(&[TAP_ANY, BODY], [0, 1, 0, 0], flex, false));
        assert!(!check(&[TAP_ANY, BODY, BODY], [0, 1, 1, 0], flex, false));
    }
    for &(cs, pips, flex, act, want) in &[
        (&[SAC_OTHER][..], [0, 0, 1, 0], false, false, false),
        (&[SAC_OTHER, SAC_OTHER], [0, 0, 1, 0], false, false, true),
        (&[SAC_OTHER, SAC_OTHER], [0, 0, 2, 0], false, false, false),
        (&[sk, bd], [0, 0, 2, 0], false, false, true),
        (&[sk, sk], [0, 0, 3, 0], false, false, false),
        (&[DUAL], [0, 0, 1, 1], false, false, true),
        (&[DUAL, BODY], [0, 0, 2, 1], false, false, true),
        (&[TREASURE, ALTAR_ANY], [0, 0, 1, 0], true, false, true),
        (&[TREASURE, ALTAR_ANY], [1, 0, 1, 0], true, false, false),
        (&[ALTAR_ANY, TREASURE], [1, 0, 1, 0], true, false, false),
        (&[ALTAR_ANY, bd, bd], [0, 1, 1, 0], true, false, true),
        (&[ALTAR_ANY, bd, bd], [1, 1, 1, 0], true, false, false),
        (&[SELF_DRAW], [0, 0, 1, 0], false, true, false),
        (&[SELF_DRAW, BODY], [0, 0, 1, 0], false, true, true),
    ] {
        assert_eq!(check(cs, pips, flex, act), want, "{cs:?} {pips:?}");
    }
}

/// CR 118.10: whether one of five colours can be paid for with a creature is
/// known at the first creature that fits. Only the source's one claim looks at
/// them all, so a creature more costs 8 reads over the decision and its list, not
/// the 48 of a search for each colour.
#[test]
fn a_colour_asks_for_one_creature_not_for_all() {
    let asked = |bodies: usize| {
        let mut cards = vec![TAP_ANY];
        cards.resize(1 + bodies, BODY);
        let (hit, n) = listed(&cards, [0, 1, 0, 0], false, false);
        assert!(hit, "{bodies} creatures");
        n
    };
    let (few, many) = (asked(4), asked(24));
    assert!(many - few <= 10 * 20, "{few} with 4 creatures, {many} with 24");
}
