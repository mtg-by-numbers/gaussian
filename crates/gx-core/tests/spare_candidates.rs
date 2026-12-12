//! Which mana sources a cost cannot spare is found in one walk of its
//! candidates, not in a walk for each source (CR 602.2b, 601.2h, 702.122a):
//! the answers, and how often a candidate is tested. Invented cards only.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types as ty;
use gx_core::control::{
    Ctx, DecisionKind, Env, Outcome, StoreRng, activate::operand, apply, game, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Part, Program, Static};

const DECK: u16 = 1;
/// A 1/1 creature with "{T}: Add {G}".
const DORK: u16 = 2;
/// A 1/1 creature with "Sacrifice this: Add {G}".
const SPAWN: u16 = 3;
/// A 3/3 creature with no ability.
const BIG: u16 = 4;
/// Artifacts with one ability each, its mana cost {1} and one or two legs.
const TAP_ONE: u16 = 10;
const TAP_TWO: u16 = 11;
const CREW_THREE: u16 = 12;
const SACRIFICE_TWO: u16 = 13;
const SACRIFICE_TWO_LEGS: u16 = 14;
/// A 1/1 creature with `{1}`, `{T}`, tap an untapped creature.
const OWN_TAP: u16 = 20;

const fn creatures(kind: u8, n: u16) -> Leg {
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    // Each candidate test then asks the program for the subtypes once.
    f.needs = pf::needs::SUBTYPES;
    Leg { kind, n, filter: f }
}
const LEGS: [Leg; 6] = [
    creatures(leg::TAP_UNTAPPED, 1),
    creatures(leg::TAP_UNTAPPED, 2),
    creatures(leg::TAP_POWER, 3),
    creatures(leg::SACRIFICE, 2),
    creatures(leg::SACRIFICE, 1),
    creatures(leg::SACRIFICE, 1),
];
const OWN: [Leg; 1] = [Leg { kind: leg::SACRIFICE_SELF, n: 0, filter: Filter::ANY }];
const GREEN: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

struct Book {
    ops: [Op; 2],
    /// Times a creature's subtypes were read: once for each candidate test.
    tests: Cell<u32>,
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, size) = match card {
            DORK | SPAWN | OWN_TAP => (ty::CREATURE, 1),
            BIG => (ty::CREATURE, 3),
            DECK => (0, 0),
            _ => (ty::ARTIFACT, 0),
        };
        Face { types, power: size, toughness: size, name: u32::from(card), ..Face::default() }
    }
    fn subtypes(&self, card: u16, _: u8) -> pf::Subtypes {
        if matches!(card, DORK | SPAWN | BIG) {
            self.tests.set(self.tests.get() + 1);
        }
        pf::Subtypes::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        a.effect.routine = 100 + card;
        match (card, i) {
            (DORK | SPAWN, 0) => {
                (a.tap, a.mana) = (card == DORK, mana_bit(false, true, false, false));
                a.costs = if card == SPAWN { &OWN } else { &[] };
                (a.effect.ops, a.effect.consts) = (&self.ops, &GREEN);
            }
            (TAP_ONE..=SACRIFICE_TWO_LEGS, 0) => {
                let k = usize::from(card - TAP_ONE);
                a.cost[GENERIC] = 1;
                a.costs = &LEGS[k..k + 1 + usize::from(card == SACRIFICE_TWO_LEGS)];
                a.effect.ops = &self.ops[1..];
            }
            (OWN_TAP, 0) => {
                a.tap = true;
                a.cost[GENERIC] = 1;
                (a.costs, a.effect.ops) = (&LEGS[..1], &self.ops[1..]);
            }
            _ => return None,
        }
        Some(a)
    }
}

type St = n4::Store;

/// Whether the first permanent's ability is offered on this board, and how
/// many candidate tests the listing made.
fn listed(board: &[u16]) -> (bool, u32) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut ops) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
    let (book, decks) = (Book { ops, tests: Cell::new(0) }, [&[DECK; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    for (k, &card) in board.iter().enumerate() {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, 300 + k as u32, to, Cause::Create).with_b(u32::from(card));
        let s = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
        s.set_controller(dec.seat);
        s.status &= !(status::SICK | status::TAPPED);
    }
    let f = cx.frame(dec.frame).unwrap();
    // The first listing settles the views; the second is the one counted.
    legal::fill(&mut cx, f, dec.kind);
    book.tests.set(0);
    let armed = gx_alloc::check::arm();
    let n = legal::fill(&mut cx, f, dec.kind);
    let tests = book.tests.get();
    let want = code(class::ACTIVATE, operand(300, 0));
    let hit = (0..n).any(|i| legal::nth(&mut cx, f, dec.kind, i) == Some(want));
    assert_eq!(armed.disarm(), 0);
    (hit, tests)
}

/// CR 601.2h, 602.2b, 702.122a: the mana must come from a source the cost can
/// spare. Two sources or more, so the sources are decided together.
#[test]
fn an_ability_is_offered_when_a_source_can_be_spared() {
    let (d, s, b) = (DORK, SPAWN, BIG);
    for (board, want) in [
        // One tapped creature: the other makes the mana.
        (&[TAP_ONE, d, d][..], true),
        // Two: no source is left over until a third creature comes.
        (&[TAP_TWO, d, d], false),
        (&[TAP_TWO, d, d, d], true),
        (&[TAP_TWO, d, d, b], true),
        (&[TAP_TWO, s, s], false),
        (&[TAP_TWO, s, s, b], true),
        // Total power 3.
        (&[CREW_THREE, d, d, d], false),
        (&[CREW_THREE, d, d, d, d], true),
        (&[CREW_THREE, d, d, b], true),
        (&[CREW_THREE, s, s, s], false),
        (&[CREW_THREE, s, s, b], true),
        // A source that only taps is still there to be sacrificed.
        (&[SACRIFICE_TWO, d, d], true),
        (&[SACRIFICE_TWO, s, s], false),
        (&[SACRIFICE_TWO, s, s, s], true),
        (&[SACRIFICE_TWO, s, s, b], true),
        // The source is tapped by its own cost (CR 107.5) and pays no leg.
        (&[OWN_TAP, s], false),
        (&[OWN_TAP, s, s], true),
        (&[OWN_TAP, d, d], true),
        // Two legs over one pool: asked one source at a time.
        (&[SACRIFICE_TWO_LEGS, s, s], false),
        (&[SACRIFICE_TWO_LEGS, s, s, s], true),
        (&[SACRIFICE_TWO_LEGS, s, d], true),
    ] {
        assert_eq!(listed(board).0, want, "{board:?}");
    }
}

/// With creatures to spare, eight more mana creatures add no candidate test to
/// a tap or sacrifice leg: the walk stops at the first one past the count.
#[test]
fn more_sources_ask_for_no_more_candidate_tests() {
    for (card, source) in [(TAP_ONE, DORK), (TAP_TWO, DORK), (SACRIFICE_TWO, SPAWN), (OWN_TAP, SPAWN)] {
        let tests = |n: usize| {
            let mut board = [source; 13];
            board[0] = card;
            let (hit, tests) = listed(&board[..=n]);
            assert!(hit, "card {card}, {n} sources");
            tests
        };
        assert_eq!(tests(4), tests(12), "card {card}");
    }
}
