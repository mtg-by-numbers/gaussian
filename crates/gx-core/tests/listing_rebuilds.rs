//! #4205: one legal listing writes nothing, so it walks `chars` at most once,
//! however many mana sources and abilities it tests (CR 601.2g, 602.2b) and
//! whatever condition a static on the board has (CR 611.3a, 119.1, 102.1).
//! Invented cards only; zero allocations.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{
    Face, Filter, Op as PartOp, Part, Program, Static, features::Features, layer, static_cond,
};

type St = n4::Store;
/// A card with no face, for the decks.
const BLANK: u16 = 1;
/// "{T}: Add one green."
const SOURCE: u16 = 2;
/// The same, and "{2}, {T}: nothing": its cost is tested against the potential
/// less this source, one walk over the sources for each.
const RIG: u16 = 3;
/// "+1/+1 to this" under the book's condition.
const BANNER: u16 = 4;
const GREEN: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const STATICS: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];

/// The cards; `cond` is the banner's condition, and `walks` counts the reads
/// of its face, one in each walk of `chars` over the battlefield.
struct Book {
    ops: [Op; 2],
    cond: u8,
    walks: Cell<u32>,
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        self.walks.update(|n| n + u32::from(card == BANNER));
        Face {
            types: if card == BLANK { 0 } else { ty::ARTIFACT },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability {
            tap: true,
            ..Ability::default()
        };
        a.effect.routine = 100 + 8 * card + u16::from(i);
        match (card, i) {
            (SOURCE | RIG, 0) => {
                a.mana = mana_bit(false, true, false, false);
                (a.effect.ops, a.effect.consts) = (&self.ops, &GREEN);
            }
            (RIG, 1) => (a.cost[GENERIC], a.effect.ops) = (2, &self.ops[1..]),
            _ => return None,
        }
        Some(a)
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == BANNER { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        ((routine, i) == (40, 0)).then_some(Part {
            layer: layer::L7C,
            op: PartOp::ModPt,
            p: 1,
            t: 1,
            filter: Filter::SELF,
            arg: 0,
            ext: 0,
            from_regs: false,
            cda: false,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, _: u16, _: u8, _: u8) -> u8 {
        self.cond
    }
    fn static_cond_arg(&self, _: u16, _: u8, _: u8) -> (u16, u8) {
        (0, 10)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

/// Lists once in a game of `seats` seats with `n` sources and `n` rigs beside
/// the banner: the walks of `chars` during the listing, and the activations.
fn list_once(seats: usize, cond: u8, n: usize) -> (u32, usize) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut ops) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
    let book = Book {
        ops,
        cond,
        walks: Cell::new(0),
    };
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    let decks = [&[BLANK; 20][..]; 4];
    let setup = game::Setup {
        decks: &decks[..seats],
        life: 20,
        format: 0,
    };
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    game::start(&mut cx, &setup).unwrap();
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
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    let cards = [BANNER]
        .into_iter()
        .chain([SOURCE, RIG].into_iter().cycle().take(2 * n));
    for (slot, card) in (300..).zip(cards) {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
        let s = cx.emit_with(&ev, &[]).unwrap().slot;
        cx.g.slots[usize::from(s)].set_controller(dec.seat);
        cx.g.slots[usize::from(s)].status &= !status::SICK;
    }
    book.walks.set(0);
    let (f, mut acts) = (cx.frame(dec.frame).unwrap(), 0);
    let armed = gx_alloc::check::arm();
    let count = legal::fill(&mut cx, f, dec.kind);
    assert_eq!(armed.disarm(), 0);
    let walks = book.walks.get();
    for i in 0..count {
        let c = legal::nth(&mut cx, f, dec.kind, i).unwrap();
        acts += usize::from(class_of(c) == class::ACTIVATE);
    }
    (walks, acts)
}

/// The walks of a listing do not grow with the board: a two-seat game in the
/// four-seat store under a life condition, and a turn or a turn-history
/// condition in both.
#[test]
fn a_listing_walks_chars_a_fixed_number_of_times() {
    for (seats, cond) in [
        (2, static_cond::LIFE_OVER_START),
        (4, static_cond::LIFE_OVER_START),
        (2, static_cond::DURING_YOUR_TURN),
        (4, static_cond::DURING_YOUR_TURN),
        (2, static_cond::TURN_HISTORY),
        (4, static_cond::TURN_HISTORY),
    ] {
        let (small, one) = list_once(seats, cond, 2);
        let (big, all) = list_once(seats, cond, 16);
        assert_eq!((one, all), (2, 16), "{seats} seats, condition {cond}");
        assert_eq!(small, big, "{seats} seats, condition {cond}: walks grow");
    }
}
