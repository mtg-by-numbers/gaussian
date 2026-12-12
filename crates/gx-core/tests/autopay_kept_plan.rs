//! An automatic payment is planned once: after each of its taps the rest of the
//! plan is followed, and it is planned again as soon as the store moved by
//! anything but that tap (CR 601.2g, 605.3a). Invented cards only; every run is
//! armed: zero allocations.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types;
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, EventKind, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Cx<'a, 'e> = Ctx<'a, 'e, Undo, (), St, StoreRng>;

/// Invented land: `{T}: add {G}`.
const FLAT: u16 = 2;
/// Invented land: `{T}: add {G}{G}`.
const DUO: u16 = 3;
/// Invented land: `{T}: add {G}` for each tapped land on the battlefield.
const ECHO: u16 = 4;
/// Invented land: `{T}: add {G}` for each land on the battlefield.
const CHOIR: u16 = 5;
/// Invented land: `{T}: add {G}{G}`, only while its controller has a tapped land.
const GATE: u16 = 6;

const GREEN: u16 = mana::key(0, 4, mana::GENERIC);
const ONE: [u32; 1] = [mana::word(GREEN, 1)];
const TWO: [u32; 1] = [mana::word(GREEN, 2)];
/// First slot of the sources.
const AT: u16 = 300;

/// A generic cost of `n`.
const fn generic(n: u8) -> Pips {
    [0, 0, 0, 0, 0, 0, 0, n]
}

struct Book {
    add: [Op; 2],
    counted: [Op; 5],
    /// Per counted land, its constants: the word with no units, one unit of it,
    /// the filter.
    counts: [[u32; 64]; 2],
    /// [`GATE`]'s condition.
    gate: [Leg; 1],
    /// Abilities asked for.
    asked: Cell<u32>,
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut counted = [Op::ZERO; 5];
        assemble(
            "COUNT r0, #2\nMUL r1, r0, k1\nADD r1, r1, k0\nADD_MANA ctx.controller, r1\nRET",
            &mut counted,
        )
        .unwrap();
        let land = u128::from(types::LAND) << sig::TYPES;
        let tapped = 1u128 << (sig::STATUS + gx_prog::filter::status::TAPPED);
        let filter = |bits: u128| {
            let mut f = Filter::ANY;
            f.clauses[0] = Clause {
                mask: bits,
                want: bits,
                ..Clause::default()
            };
            f.n = 1;
            f.with_reads()
        };
        let counts = [land | tapped, land].map(|bits| {
            let mut k = [0u32; 64];
            (k[0], k[1]) = (mana::word(GREEN, 0), 1 << 16);
            assert_ne!(filter(bits).encode(&mut k[2..]), 0);
            k
        });
        Self {
            add,
            counted,
            counts,
            gate: [Leg {
                kind: leg::REQUIRES_CONTROL,
                n: 1,
                filter: filter(land | tapped),
            }],
            asked: Cell::new(0),
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card >= FLAT { types::LAND } else { 0 },
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.asked.update(|n| n + 1);
        let (ops, consts): (&[Op], &[u32]) = match card {
            FLAT => (&self.add, &ONE),
            DUO | GATE => (&self.add, &TWO),
            ECHO => (&self.counted, &self.counts[0]),
            CHOIR => (&self.counted, &self.counts[1]),
            _ => return None,
        };
        (i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                regs: 2,
                routine: 20 + card,
                ..Spell::EMPTY
            },
            costs: if card == GATE { &self.gate } else { &[] },
            identity: 0,
            zone: 0,
        })
    }
}

/// Puts `card` on the battlefield in `slot` under seat 0.
fn enter(cx: &mut Cx<'_, '_>, slot: u16, card: u16) {
    let b = cx.batch().unwrap();
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    let ev = Event::zone_move(b, u32::from(slot), to, Cause::Create).with_b(u32::from(card));
    let s = cx.emit_with(&ev, &[]).unwrap().slot;
    cx.g.slots[usize::from(s)].set_controller(0);
}

fn tap(cx: &mut Cx<'_, '_>, slot: u16) {
    let b = cx.batch().unwrap();
    let obj = gx_state::store::ObjRef {
        slot,
        incarnation: cx.g.slots[usize::from(slot)].incarnation,
    };
    cx.emit(&Event::new(EventKind::Tap, b).with_a(obj.to_u32()))
        .unwrap();
}

/// Adds `n` green mana to seat 0's pool.
fn add(cx: &mut Cx<'_, '_>, n: u8) {
    let b = cx.batch().unwrap();
    let ev = Event::new(EventKind::AddMana, b)
        .with_seat(0)
        .with_c(mana::word(GREEN, n));
    cx.emit(&ev).unwrap();
}

/// Runs `f` in one transition of a game in which seat 0 controls `cards`, in
/// that order from slot [`AT`].
fn with<R>(cards: &[u16], f: impl FnOnce(&mut Cx<'_, '_>, &Book) -> R) -> R {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let mut x = Box::new(Scratch::ZERO);
    let book = Book::new();
    g.set_rng(&Xoshiro256::from_seed(3));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    let mut cx = Cx::new(&mut *g, &mut *d, &mut log, &mut env);
    let setup = Setup {
        decks: &[&[1; 20][..]; 4],
        life: 20,
        format: 0,
    };
    game::start_with(&mut cx, &setup, Options { autopay: true }).unwrap();
    for (slot, &card) in (AT..).zip(cards) {
        enter(&mut cx, slot, card);
    }
    let armed = gx_alloc::check::arm();
    let out = f(&mut cx, &book);
    assert_eq!(armed.disarm(), 0);
    out
}

/// The slot the rule taps next for `{n}`, from [`AT`]; none once the pool pays.
fn next(cx: &mut Cx<'_, '_>, n: u8) -> Option<u16> {
    match autopay::next(cx, 0, &generic(n)) {
        Auto::Activate(slot, 0) => Some(slot - AT),
        Auto::Pay => None,
        other => panic!("{other:?}"),
    }
}

/// Four taps in a row: the sources tapped, and the abilities asked for after
/// the first plan.
fn four(cards: &[u16]) -> ([u16; 4], u32) {
    with(cards, |cx, book| {
        let (mut taps, mut first) = ([0; 4], 0);
        for (i, t) in taps.iter_mut().enumerate() {
            *t = next(cx, 4).unwrap();
            if i == 0 {
                first = book.asked.get();
            }
            tap(cx, AT + *t);
            add(cx, 1);
        }
        assert_eq!(next(cx, 4), None, "the pool pays");
        (taps, book.asked.get() - first)
    })
}

/// CR 601.2g, 605.3a: no source is asked again for the later taps of a payment,
/// however many the seat has.
#[test]
fn a_payment_is_planned_once() {
    assert_eq!(four(&[FLAT; 5]), ([0, 1, 2, 3], 0), "five lands");
    assert_eq!(four(&[FLAT; 12]), ([0, 1, 2, 3], 0), "twelve lands");
}

/// CR 106.4, 605.3b: a source that adds an amount counted from the board is in
/// a kept plan like any other.
#[test]
fn a_count_of_lands_is_kept_in_a_plan() {
    // {8}: five lands, so the count adds five, and the three lowest others.
    let got = with(&[FLAT, FLAT, FLAT, FLAT, CHOIR], |cx, book| {
        let a = next(cx, 8);
        let first = book.asked.get();
        tap(cx, AT);
        add(cx, 1);
        (a, next(cx, 8), book.asked.get() - first)
    });
    assert_eq!(got, (Some(0), Some(1), 0));
}

/// CR 106.4, 605.3b: but a count of tapped permanents grows with each tap, so
/// beside one the payment is planned again.
#[test]
fn a_plan_beside_a_count_of_tapped_lands_is_made_again() {
    // {3}: no land is tapped, so the count adds nothing and the three others
    // pay. After one tap it adds one, and its slot is the lowest left.
    let got = with(&[FLAT, ECHO, FLAT, FLAT], |cx, _| {
        let a = next(cx, 3);
        tap(cx, AT);
        add(cx, 1);
        (a, next(cx, 3))
    });
    assert_eq!(got, (Some(0), Some(1)));
}

/// CR 602.1b, 605.3b: a condition that a tap makes true gives the payment a
/// source it did not have, so beside one the payment is planned again.
#[test]
fn a_plan_beside_a_condition_on_tapped_lands_is_made_again() {
    // {3}: the gate is shut, so the three others pay. After one tap it is open
    // and pays the rest alone.
    let got = with(&[FLAT, FLAT, FLAT, GATE], |cx, _| {
        let a = next(cx, 3);
        tap(cx, AT);
        add(cx, 1);
        (a, next(cx, 3))
    });
    assert_eq!(got, (Some(0), Some(3)));
}

/// CR 605.3b, 603.2: what else moves after a tap may make another plan better,
/// and the kept one is not followed.
#[test]
fn a_plan_is_made_again_when_more_than_its_tap_moved() {
    type Move = fn(&mut Cx<'_, '_>);
    let cases: [(&str, Move, Option<u16>); 4] = [
        ("nothing else", |_| {}, Some(1)),
        (
            "one mana more: two sources are too many",
            |cx| add(cx, 1),
            Some(3),
        ),
        (
            "a better source enters",
            |cx| enter(cx, AT + 9, CHOIR),
            Some(9),
        ),
        ("the next source is tapped", |cx| tap(cx, AT + 1), Some(2)),
    ];
    for (why, also, want) in cases {
        // {4}: the two-mana land and the two lowest others.
        let got = with(&[FLAT, FLAT, FLAT, DUO], |cx, _| {
            assert_eq!(next(cx, 4), Some(0), "{why}");
            tap(cx, AT);
            add(cx, 1);
            also(cx);
            next(cx, 4)
        });
        assert_eq!(got, want, "{why}");
    }
}
