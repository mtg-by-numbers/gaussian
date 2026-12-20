//! Unit tests for `afford::fed` on the seed 1245 board shape of #6401, with
//! invented cards (CR 605.3a, 113.7a, 118.3).

use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n2::Scratch;
use gx_state::store::n2;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

use super::super::Afford;
use crate::control::game::{self, Options, Setup};
use crate::control::{Ctx, Env, StoreRng};
use crate::cost::WidePips;

type St = n2::Store;
type Dv = n2::Derived;
type J = Undo;

/// No `{T}`, once each turn: `{1}`: Add one mana of colour `i` (ab 0 to 4).
const PRISM: u16 = 30;
/// `{T}`, sacrifice another permanent (any): Add {R}{R} (ab 0).
const KILN: u16 = 31;
/// `{T}`: Add one mana of colour `i` (ab 0 to 4).
const ELK: u16 = 32;
/// `{T}`: Add {R}{R}, no sacrifice (ab 0).
const PLAIN_KILN: u16 = 33;

const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8, n: u8) -> u32 {
    unit::word(unit::key(0, ty, unit::GENERIC), n)
}

const ONE: [u32; 5] = [word(0, 1), word(1, 1), word(2, 1), word(3, 1), word(4, 1)];
const TWO_R: [u32; 1] = [word(3, 2)];
const ONCE: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 5,
    filter: Filter::ANY,
}];
const SAC_OTHER: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 1,
    filter: Filter::ANY,
}];
const ONE_GENERIC: Pips = {
    let mut p = [0u8; 8];
    p[GENERIC] = 1;
    p
};

struct Book {
    add: [Op; 3],
}

impl Book {
    fn mana(
        &self,
        r: u16,
        cost: Pips,
        tap: bool,
        k: &'static [u32],
        l: &'static [Leg],
    ) -> Ability<'_> {
        Ability {
            any_player: false,
            cost,
            tap,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: k,
                routine: r,
                ..Spell::EMPTY
            },
            costs: l,
            identity: 0,
            zone: 0,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        let c = usize::from(i);
        Some(match (card, i) {
            (PRISM, 0..=4) => self.mana(r, ONE_GENERIC, false, &ONE[c..=c], &ONCE),
            (KILN, 0) => self.mana(r, [0; 8], true, &TWO_R, &SAC_OTHER),
            (ELK, 0..=4) => self.mana(r, [0; 8], true, &ONE[c..=c], &[]),
            (PLAIN_KILN, 0) => self.mana(r, [0; 8], true, &TWO_R, &[]),
            _ => return None,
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
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

/// Runs `f` on a started game where seat 0 controls `cards` in order, handing
/// it the slot of the first.
fn with_board<R>(
    cards: &[u16],
    f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>, &Book, u16) -> R,
) -> R {
    let mut g = St::EMPTY;
    let mut d = Dv::ZERO;
    let mut x = Scratch::ZERO;
    let mut add = [Op::ZERO; 3];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book { add };
    g.set_rng(&Xoshiro256::from_seed(7));
    let decks: [&[u16]; 2] = [&DECK; 2];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &book, &mut x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let setup = Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    game::start_with(&mut cx, &setup, Options { autopay: false }).unwrap();
    let mut first = None;
    for (k, &card) in cards.iter().enumerate() {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(2), Pos::Bottom);
        let ev = Event::zone_move(b, 160 + k as u32, to, Cause::Create).with_b(u32::from(card));
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[usize::from(o.slot)].set_controller(0);
        first = first.or(Some(o.slot));
    }
    cx.pull(gx_view::derive::ViewId::SbaCand).unwrap();
    f(&mut cx, &book, first.unwrap())
}

/// The window of a cast of `typed` (`W, U, B, R, G, C, S`), nothing barred.
fn win(typed: [u8; 7]) -> super::Win {
    super::Win {
        bar: crate::control::activate::Bar::NONE,
        admit: 0,
        total: WidePips { typed, generic: 0 },
    }
}

/// CR 605.3a, 113.7a (#6401, seed 1245): with nothing in the pool, the filter
/// is listed for each colour when the creature that sacrifices another
/// permanent can pay its `{1}` only by sacrificing the filter's own permanent
/// and a `{B}{R}` spell stays payable (one `{R}` into the `{1}`, the filter's
/// `{B}`). Not for `{B}{R}{R}`, which the `{1}` leaves short (the filter's own
/// yield never pays its cost), nor when that creature has a second candidate
/// (the floated order pays the same), nor beside a helper that sacrifices
/// nothing; no window lists it outside a payment (`pays`, `Place::Out`).
#[test]
fn a_filter_is_listed_when_only_sacrificing_its_own_source_pays_it() {
    const BR: [u8; 7] = [0, 0, 1, 1, 0, 0, 0];
    const BRR: [u8; 7] = [0, 0, 1, 2, 0, 0, 0];
    for (board, typed, want) in [
        (&[PRISM, KILN][..], BR, true),
        (&[PRISM, KILN][..], BRR, false),
        (&[PRISM, KILN, ELK][..], BR, false),
        (&[PRISM, PLAIN_KILN, ELK][..], BR, false),
    ] {
        with_board(board, |cx, book, prism| {
            // Only the black one: the other colours leave the `{B}` unpaid.
            for i in 0..5 {
                let ab = book.ability_of(PRISM, i).unwrap();
                assert!(super::shaped(&ab));
                let listed = super::listed(cx, 0, (prism, &ab), &win(typed)).unwrap();
                assert_eq!(listed, want && i == 2, "{board:?} {typed:?} {i}");
                let mut af = Afford::new();
                let out = super::pays(cx, (0, prism), &ab, &mut af).unwrap();
                assert!(!out, "{board:?} {i}: out of a window");
            }
        });
    }
}

/// The shapes the window never lets in this way: a mana ability with `{T}`, or
/// with no mana cost, or that sacrifices its own source.
#[test]
fn only_an_untapped_mana_cost_filter_is_shaped() {
    let mut add = [Op::ZERO; 3];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book { add };
    assert!(!super::shaped(&book.ability_of(ELK, 0).unwrap()));
    assert!(!super::shaped(&book.ability_of(KILN, 0).unwrap()));
    let tapped = book.mana(0, ONE_GENERIC, true, &ONE[..1], &[]);
    assert!(!super::shaped(&tapped));
    const SELF: [Leg; 1] = [Leg {
        kind: leg::SACRIFICE_SELF,
        n: 1,
        filter: Filter::ANY,
    }];
    assert!(!super::shaped(&book.mana(
        0,
        ONE_GENERIC,
        false,
        &ONE[..1],
        &SELF
    )));
}
