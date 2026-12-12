//! The work of a decision does not grow with the size of the libraries
//! (issue #4533, part of #2925). The same scripted game runs twice, on a
//! position with ten cards a seat and on one with ninety, the extra cards
//! under each library and never drawn. Work is counted, not timed: each read
//! of a derived view and each lookup the program answers. A loop over every
//! card of the game shows as a count that grows with the libraries. Stages: a
//! listing, a cast with a target, its resolution (a creature dies, the
//! state-based pass), the way to an attack, and the next turn (untap, refresh).

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::Filter as PFilter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Bop;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{DerivedRegions, EmitDerived, EmitStore, Event, Regions, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, zone_bit};
use gx_view::derive::{Buffer, Facts, Parts, Source, View};
use gx_view::sba_cand::ty::LEGENDARY;

const PLAIN: u16 = 1;
const BOLT: u16 = 2;
const ANTHEM: u16 = 3;
const KING_A: u16 = 4;
const KING_B: u16 = 5;
const STEALER: u16 = 6;
/// Library filler: no board or hand card is one.
const FILLER: u16 = 100;
const PUMP: u16 = 400;
const TAKE: u16 = 401;
const ROUTINE: u16 = 7;
const SMALL: usize = 10;
const BIG: usize = 90;

/// What a decision's work is made of: view reads and program lookups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Work {
    views: u32,
    lookups: u32,
}

struct Counting {
    inner: n4::Derived,
    views: Cell<u32>,
}

impl EmitDerived for Counting {
    const ZERO: Self = Self {
        inner: n4::Derived::ZERO,
        views: Cell::new(0),
    };
    fn regions(&mut self) -> DerivedRegions<'_> {
        self.inner.regions()
    }
}

impl Buffer for Counting {
    fn parts(&mut self) -> Parts<'_> {
        self.inner.parts()
    }
    fn view(&self) -> View<'_> {
        self.views.set(self.views.get() + 1);
        self.inner.view()
    }
    fn fresh_mask(&self) -> u32 {
        self.inner.fresh_mask()
    }
}

struct Store {
    inner: n4::Store,
}

impl EmitStore for Store {
    type Derived = Counting;
    type Marks = <n4::Store as EmitStore>::Marks;
    const SLOTS: usize = n4::S;
    fn regions(&mut self) -> Regions<'_, Self::Marks> {
        self.inner.regions()
    }
}

impl Source for Store {
    fn facts(&self) -> Facts<'_> {
        self.inner.facts()
    }
}

#[rustfmt::skip]
const fn on_bf(routine: u16) -> [Static; 1] {
    [Static { routine, parts: 1, zones: zone_bit::BATTLEFIELD }]
}
const STATICS: [Static; 1] = on_bf(PUMP);
const TAKES: [Static; 1] = on_bf(TAKE);
#[rustfmt::skip]
const PERMANENT: [Target; 1] = [Target {
    zones: 1 << 2, types: CREATURE, players: false, filter: PFilter::ANY,
    gift_only: false, kicked_only: false,
}];

/// The cards, counting every lookup.
struct Book {
    ops: [gx_prog::op::d02_ir_program_filters::Op; 8],
    n: usize,
    lookups: Cell<u32>,
}

impl Book {
    fn new() -> Self {
        let mut ops = [Bop::ZERO; 8];
        let n = assemble("DESTROY r0\nRET", &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            lookups: Cell::new(0),
        }
    }

    fn seen(&self) {
        self.lookups.set(self.lookups.get() + 1);
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        self.seen();
        let (types, supertypes) = match card {
            BOLT => (INSTANT, 0),
            ANTHEM => (ARTIFACT, 0),
            KING_A | KING_B => (CREATURE, LEGENDARY),
            _ => (CREATURE, 0),
        };
        // The two kings are one name (CR 704.5j).
        Face {
            types,
            supertypes,
            name: 500 + u32::from(if card == KING_B { KING_A } else { card }),
            power: 2,
            toughness: 2,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        self.seen();
        match card {
            ANTHEM => &STATICS,
            STEALER => &TAKES,
            _ => &[],
        }
    }
    #[rustfmt::skip]
    fn part(&self, routine: u16, _: u8) -> Option<Part> {
        let other = Filter { other: true, types_any: CREATURE, ..Filter::default() };
        let (layer, op, arg, p, filter) = match routine {
            PUMP => (layer::L7C, Op::ModPt, 0, 1, Filter::default()),
            TAKE => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, other),
            _ => return None,
        };
        Some(Part { ext: 0, layer, op, arg, p, t: p, from_regs: false, cda: false, filter })
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.seen();
        (card == BOLT).then(|| self.bolt())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.bolt())
    }
}

impl Book {
    fn bolt(&self) -> Spell<'_> {
        Spell {
            targets: &PERMANENT,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

/// What a board holds, by seat: `(seat, card)` pairs on the battlefield.
type Board = &'static [(u8, u16)];

const FEW: Board = &[(0, PLAIN), (0, PLAIN), (1, PLAIN), (1, PLAIN)];
/// Statics (two pumps), a legendary name twice for one seat, a control effect.
#[rustfmt::skip]
const WIDE: Board = &[
    (0, PLAIN), (0, ANTHEM), (0, KING_A), (0, KING_B),
    (1, PLAIN), (1, KING_A), (1, ANTHEM), (1, STEALER), (2, PLAIN),
];

struct World {
    g: Box<Store>,
    d: Box<Counting>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(library: usize, board: Board) -> Self {
        let mut w = Self {
            g: Box::new(Store {
                inner: n4::Store::EMPTY,
            }),
            d: Box::new(Counting::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.inner.set_rng(&Xoshiro256::from_seed(11));
        let deck = [PLAIN; SMALL];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        // The extra cards go under the deck: a draw takes the top.
        for seat in 0..4u8 {
            for k in 0..library - SMALL {
                w.put(
                    FILLER + k as u16,
                    seat,
                    pack_dest(zone::library(usize::from(seat)), Pos::Bottom),
                );
            }
        }
        for &(seat, card) in board {
            let o = w.put(card, seat, pack_dest(zone::battlefield(4), Pos::Bottom));
            w.g.inner.slots[usize::from(o.slot)].status &= !status::SICK;
        }
        let active = active_of(&mut w);
        w.put(
            BOLT,
            active,
            pack_dest(zone::hand(usize::from(active)), Pos::Top),
        );
        w.step_to_priority();
        w
    }

    fn put(&mut self, card: u16, seat: u8, to: u32) -> ObjRef {
        let free = &self.g.inner.free;
        let slot = (0..n4::S).find(|&i| zone::bit(free, i)).unwrap() as u32;
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24);
        emit::<NoJournal, (), Store>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap()
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut (), &mut env))
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<NoJournal, (), Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<NoJournal, (), Store, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn step_to_priority(&mut self) -> u8 {
        let mut o = self.step();
        loop {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d.seat;
            }
            o = self.apply(&d, 0);
        }
    }

    /// The listing: every entry of the decision, read as a client reads it.
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let nth = |cx: &mut Ctx<'_, '_, NoJournal, (), Store, StoreRng>, i: u16| {
            let f = cx.frame(d.frame).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        };
        self.with(|cx| (0..d.count).map(|i| nth(cx, i)).collect())
    }

    fn work(&mut self) -> Work {
        Work {
            views: self.d.views.replace(0),
            lookups: self.book.lookups.replace(0),
        }
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// The scripted game's work, by stage.
fn play(library: usize, board: Board) -> Vec<(&'static str, Work)> {
    let mut w = World::new(library, board);
    let mut out = Vec::new();
    // The decision that offers the cast.
    // Its first reads build every view from zero: a game's one-time cost,
    // not a decision's, so one listing warms them and is not counted.
    let d = decision(w.step());
    w.list(&d);
    w.work();
    let codes = w.list(&d);
    out.push(("listing", w.work()));
    let cast = codes
        .iter()
        .position(|&c| class_of(c) == class::CAST)
        .expect("the bolt is offered") as u16;
    // Cast it at the first target listed, then everyone passes: it resolves,
    // the creature dies, the state-based pass runs.
    let t = decision(w.apply(&d, cast));
    w.list(&t);
    let mut o = w.apply(&t, 0);
    out.push(("cast with a target", w.work()));
    for _ in 0..4 {
        let d = decision(o);
        o = w.apply(&d, 0);
    }
    out.push(("a creature dies", w.work()));
    // To the attack: declare the first attacker offered, if any, then pass
    // until the turn passes to another seat (its untap, its draw).
    let mut attacked = false;
    let mut turn_work = Work::default();
    let start = active_of(&mut w);
    for _ in 0..4000 {
        let d = decision(o);
        let i = if d.kind == DecisionKind::DeclareAttackers && !attacked {
            let codes = w.list(&d);
            codes
                .iter()
                .position(|&c| class_of(c) == class::ATTACK)
                .map_or(0, |p| p as u16)
        } else {
            0
        };
        if d.kind == DecisionKind::DeclareAttackers {
            attacked = true;
            out.push(("up to the attack", w.work()));
        }
        o = w.apply(&d, i);
        if attacked && active_of(&mut w) != start {
            turn_work = w.work();
            break;
        }
    }
    out.push(("the turn after: untap and refresh", turn_work));
    out
}

fn active_of(w: &mut World) -> u8 {
    gx_core::control::step::active(&mut *w.g)
}

/// Named exceptions: `(board, stage, lookups, views, why)`: a stage whose work
/// grows with the libraries today by exactly this much, the loop and its share
/// of the big run's stage, and the issue that owns it. The list may only
/// shrink: a fix deletes its line, and a line whose number is wrong fails.
const KNOWN: &[(&str, &str, u32, u32, &str)] = &[(
    "wide",
    "up to the attack",
    960,
    0,
    "chars::refresh seed_walk reads the face of every slot an effect reaches, library \
     cards too: 960 of 1816 lookups (53%) at 90 cards; #2925, the next cause on its list",
)];

#[test]
fn a_decision_costs_the_same_with_bigger_libraries() {
    let boards: [(&str, Board); 2] = [("few", FEW), ("wide", WIDE)];
    let mut bad = Vec::new();
    for (name, board) in boards {
        let (small, big) = (play(SMALL, board), play(BIG, board));
        assert_eq!(small.len(), big.len(), "{name}: the same stages ran");
        for ((stage, a), (_, b)) in small.iter().zip(&big) {
            let grew = (
                b.lookups.saturating_sub(a.lookups),
                b.views.saturating_sub(a.views),
            );
            let known = KNOWN
                .iter()
                .find(|k| k.0 == name && k.1 == *stage)
                .map_or((0, 0), |k| (k.2, k.3));
            if grew != known {
                bad.push(format!(
                    "{name} / {stage}: grew by {grew:?} (lookups, views), named {known:?}: \
                     small {a:?}, big {b:?}"
                ));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "work and the named list differ:\n{}",
        bad.join("\n")
    );
}
