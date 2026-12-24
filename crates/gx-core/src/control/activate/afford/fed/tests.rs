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
/// `{1}, {T}`: Add {W} (ab 0); `{2}, {T}`: Add {W} (ab 1).
const STONE: u16 = 34;
/// `{1}`: Add {W} (ab 0); `{T}`: Add {W} (ab 1).
const CENSER: u16 = 35;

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

const TWO_GENERIC: Pips = {
    let mut p = [0u8; 8];
    p[GENERIC] = 2;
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
            (STONE, 0) => self.mana(r, ONE_GENERIC, true, &ONE[..1], &[]),
            (STONE, 1) => self.mana(r, TWO_GENERIC, true, &ONE[..1], &[]),
            (CENSER, 0) => self.mana(r, ONE_GENERIC, false, &ONE[..1], &[]),
            (CENSER, 1) => self.mana(r, [0; 8], true, &ONE[..1], &[]),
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

/// What `quick` tells of an ability with a mana cost without the potential
/// (CR 605.3a, 601.2g, #6782): a yes from one other plain source, a no from a
/// board that has nothing to begin with, and nothing where a cost leg, a second
/// choice or another ability with a mana cost could change the answer.
#[test]
fn a_plain_source_answers_a_paid_mana_ability_without_the_potential() {
    use super::super::quick::{Seen, quick};
    for (board, i, want) in [
        (&[STONE][..], 0, Some(false)),
        (&[STONE, STONE][..], 0, Some(false)),
        (&[STONE, ELK][..], 0, Some(true)),
        (&[STONE, PLAIN_KILN][..], 1, Some(true)),
        (&[STONE, ELK][..], 1, None),
        (&[STONE, KILN][..], 0, None),
        (&[STONE, PRISM][..], 0, Some(false)),
        (&[STONE, STONE, PLAIN_KILN][..], 0, Some(true)),
    ] {
        with_board(board, |cx, book, stone| {
            let ab = book.ability_of(STONE, i).unwrap();
            let mut memo = crate::control::activate::plain::Memo::new();
            let (how, mut seen) = ((&ab.cost, 0), Seen::NONE);
            let got = quick(cx, (0, stone), &ab, how, &mut memo, &mut seen).unwrap();
            assert_eq!(got, want, "{board:?} {i}");
        });
    }
}

/// The same for an ability with no `{T}`: its own permanent adds nothing while each of its
/// abilities waits for the same mana, and is left to the potential when one could begin
/// (CR 602.2b, 605.3a).
#[test]
fn an_ability_without_a_tap_gets_nothing_from_its_own_waiting_siblings() {
    use super::super::quick::{Seen, quick};
    for (board, want) in [
        (&[PRISM][..], Some(false)),
        (&[PRISM, PRISM][..], Some(false)),
        (&[PRISM, KILN][..], None),
        // Its limit is a cost leg, which takes no permanent.
        (&[PRISM, ELK][..], Some(true)),
        (&[CENSER][..], None),
        (&[CENSER, PLAIN_KILN][..], Some(true)),
    ] {
        with_board(board, |cx, book, first| {
            let ab = book.ability_of(board[0], 0).unwrap();
            let mut memo = crate::control::activate::plain::Memo::new();
            let (how, mut seen) = ((&ab.cost, 0), Seen::NONE);
            let got = quick(cx, (0, first), &ab, how, &mut memo, &mut seen).unwrap();
            assert_eq!(got, want, "{board:?}");
            // A no is not walked for again: the next one of that cost is told nothing, not listed.
            let again = quick(cx, (0, first), &ab, how, &mut memo, &mut seen).unwrap();
            let told = want.filter(|&w| w);
            assert_eq!(again, told, "{board:?} again");
        });
    }
}

/// The source that paid one cost alone answers for the next permanent with that cost, never for
/// itself nor for another cost (CR 605.3a, 118.3).
#[test]
fn what_paid_alone_is_remembered_for_that_cost_and_other_permanents() {
    use super::super::quick::{Seen, quick};
    with_board(&[STONE, PLAIN_KILN], |cx, book, stone| {
        let (one, two) = (
            book.ability_of(STONE, 0).unwrap(),
            book.ability_of(STONE, 1).unwrap(),
        );
        let mut memo = crate::control::activate::plain::Memo::new();
        let mut seen = Seen::NONE;
        let mut ask = |slot, ab: &Ability<'_>| {
            let got = quick(cx, (0, slot), ab, (&ab.cost, 0), &mut memo, &mut seen).unwrap();
            (got, seen.sole)
        };
        let (got, paid) = ask(stone, &one);
        assert_eq!(got, Some(true));
        let (kiln, cost, ..) = paid.unwrap();
        assert!(kiln != stone && cost == ONE_GENERIC);
        assert_eq!(ask(stone, &two).1, Some((kiln, TWO_GENERIC, 0, 0)));
        // The kiln asked for itself finds the stone alone, which has nothing to begin with.
        assert_eq!(
            ask(kiln, &two),
            (Some(false), Some((kiln, TWO_GENERIC, 0, 0)))
        );
    });
}

/// A paid mana ability has one answer, whether it is asked about alone, first or last in a listing,
/// and permanents that are the same have the same answer (CR 605.3a, 602.2b, #6782).
#[test]
fn a_paid_mana_ability_has_one_answer_in_any_order() {
    use super::super::pays_windowed;
    for (board, want) in [
        // Only a sacrifice of another permanent pays, which no plain source does.
        (&[STONE, STONE, KILN, KILN][..], [false; 2]),
        // The kiln has to sacrifice another permanent, and the stone asked about is the only one.
        (&[STONE, KILN][..], [false; 2]),
        (&[STONE, STONE, PRISM, PRISM][..], [false; 2]),
        // Two of the last pay {2} together, the prism once with the mana of one.
        (&[STONE, PRISM, PRISM, ELK, ELK][..], [true; 2]),
        (&[STONE, STONE, PRISM, ELK][..], [true, false]),
    ] {
        with_board(board, |cx, book, first| {
            let mut asks = [(0, 0); 16];
            let mut n = 0;
            for (k, &card) in board.iter().enumerate() {
                for i in 0..5 {
                    let paid = book.ability_of(card, i).filter(|ab| ab.cost != [0; 8]);
                    if paid.is_some() && n < asks.len() {
                        (asks[n], n) = ((k, i), n + 1);
                    }
                }
            }
            let asks = &asks[..n];
            let ask = |cx: &mut Ctx<'_, '_, J, (), St, StoreRng>, af: &mut Afford, (k, i)| {
                let ab = book.ability_of(board[k], i).unwrap();
                pays_windowed(cx, (0, first + k as u16), &ab, af).unwrap()
            };
            let mut alone = [false; 16];
            for (to, &a) in alone.iter_mut().zip(asks) {
                *to = ask(cx, &mut Afford::new(), a);
                if board[a.0] == STONE {
                    assert_eq!(*to, want[usize::from(a.1)], "{board:?} {a:?}");
                }
            }
            for back in [false, true] {
                cx.env.judge.begin(true);
                let mut af = Afford::new();
                for j in 0..n {
                    let j = if back { n - 1 - j } else { j };
                    let got = ask(cx, &mut af, asks[j]);
                    assert_eq!(got, alone[j], "{board:?} {:?} back {back}", asks[j]);
                }
                cx.env.judge.begin(false);
            }
        });
    }
}
