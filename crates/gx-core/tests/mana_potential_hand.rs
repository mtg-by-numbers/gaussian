//! Mana abilities whose cost discards or exiles cards from the hand, in the
//! mana potential (CR 601.2a, 601.2g-h, 602.2b, 605.1a, 118.3; #6242): each
//! card but one counts, the one standing for the spell cast from the hand.
//! Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{
    Ctx, DecisionKind, Env, Outcome, StoreRng, activate::operand, apply, game, step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{EmitStore, Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program};

const SPELL: u16 = 1;
const DISCARD_B: u16 = 2; // Artifact: "Discard a card: Add {B}"
const EXILE_TWO_B: u16 = 3; // Artifact: "Exile two cards from your hand: Add {B}"
const TAP_DISCARD_B: u16 = 4; // Artifact: "{T}, Discard a card: Add {B}"
const ACT: u16 = 5; // Artifact: "{2}: RET"
const FOREST: u16 = 6; // Land: "{T}: Add {G}"
const B: [u32; 1] = [mana::word(mana::key(0, 2, mana::GENERIC), 1)];
const G: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const LEGS: [Leg; 2] = [
    Leg {
        kind: leg::DISCARD,
        n: 1,
        filter: Filter::ANY,
    },
    Leg {
        kind: spell_legs::EXILE_FROM_HAND,
        n: 2,
        filter: Filter::ANY,
    },
];

struct Book([Op; 2], Pips);
impl Book {
    fn mana(&self, r: u16, tap: bool, col: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, col, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            DISCARD_B | EXILE_TWO_B | TAP_DISCARD_B | ACT => ty::ARTIFACT,
            FOREST => ty::LAND,
            _ => return f,
        };
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.1, &self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 8 * card + u16::from(i);
        match (card, i) {
            (DISCARD_B, 0) => Some(self.mana(r, false, &B, &LEGS[0..1])),
            (EXILE_TWO_B, 0) => Some(self.mana(r, false, &B, &LEGS[1..2])),
            (TAP_DISCARD_B, 0) => Some(self.mana(r, true, &B, &LEGS[0..1])),
            (FOREST, 0) => Some(self.mana(r, true, &G, &[])),
            (ACT, 0) => {
                let mut a = Ability::default();
                (a.cost[GENERIC], a.effect.ops, a.effect.routine) = (2, &self.0[1..], r);
                Some(a)
            }
            _ => None,
        }
    }
}

type St = n4::Store;
const fn black(n: u8) -> Pips {
    [0, 0, n, 0, 0, 0, 0, 0]
}

/// Whether the first priority decision lists a cast of the spell (or, with
/// `act`, the activation of the first permanent) on battlefield `bf`, the
/// spell costing `cost`; the seat's hand is seven copies of the spell.
fn listed(bf: &[u16], cost: Pips, act: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let (book, decks) = (Book(add, cost), [&[SPELL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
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
    }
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
    let seat = dec.seat;
    {
        let r = g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        assert_eq!(hand.len(), 7);
    }
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let bf_z = pack_dest(zone::battlefield(4), Pos::Bottom);
        for (k, &card) in bf.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev =
                Event::zone_move(b, 300 + k as u32, bf_z, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(seat);
            sl.status &= !(status::SICK | status::TAPPED);
        }
    }
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let (count, want) = (
        legal::fill(&mut cx, f, k),
        code(class::ACTIVATE, operand(300, 0)),
    );
    let hit = (0..count).any(|i| {
        let c = legal::nth(&mut cx, f, k, i).unwrap();
        (act && c == want) || (!act && class_of(c) == class::CAST)
    });
    assert_eq!(armed.disarm(), 0);
    hit
}

/// Seven cards in hand, one of them the spell: six are there to discard, and
/// three pairs to exile (CR 601.2a, 601.2g).
#[test]
fn each_hand_card_but_the_spell_pays_a_hand_cost() {
    let (d, e, t, f) = (DISCARD_B, EXILE_TWO_B, TAP_DISCARD_B, FOREST);
    for &(bf, cost, want) in &[
        (&[d][..], black(1), true),
        (&[d], black(6), true),
        (&[d], black(7), false), // the spell cannot discard itself
        (&[e], black(3), true),
        (&[e], black(4), false),
        (&[t], black(1), true),
        (&[t], black(2), false), // its {T} pays once
        (&[t, t], black(2), true),
        (&[d, f], [0, 0, 6, 0, 1, 0, 0, 0], true),
        (&[d, e], black(3), true),
        (&[d, e], black(7), false), // both legs share the six cards
        (&[f], black(1), false),
    ] {
        assert_eq!(listed(bf, cost, false), want, "{bf:?} {cost:?}");
    }
}

/// An activation's `{2}` is paid by discarding two cards (CR 602.2b, 601.2g).
#[test]
fn an_activation_is_paid_by_a_hand_cost() {
    assert!(listed(&[ACT, DISCARD_B], black(0), true));
    assert!(!listed(&[ACT], black(0), true));
}
