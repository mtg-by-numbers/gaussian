//! Gift (CR 702.174a, 702.174m; 601.2b, 601.2c; D-ARCH1): the promise is a
//! per-object fact, so its answer lists each live opponent once and a rolled
//! back cast leaves the word as it was. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::cast::{self, Asked};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const ROUTINE: u16 = 7;
const CARD: u16 = 1;
const SEATS: usize = 4;
const LEFT: usize = 2;

const PLAYER: [Target; 1] = [Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
}];

struct Book {
    ops: [Op; 4],
    n: usize,
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("GAIN_LIFE ctx.controller, #2\nRET", &mut ops).unwrap() + 1;
        Self { ops, n }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &PLAYER,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 0,
            routine: ROUTINE,
            modes: 0,
            x: false,
            divide: 0,
            gift: true,
        }
    }
}

impl Program for Book {
    fn face(&self, _card: u16, _face: u8) -> Face {
        Face {
            types: gx_compile::layout::types::INSTANT,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _card: u16, _face: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

const DECK: [u16; 20] = [CARD; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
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
        // One opponent has left the game (CR 800.4a): its seat is never a
        // gift answer.
        let at = core::mem::offset_of!(SeatHeader, left);
        w.g.header.seat_fields[at] |= 1 << LEFT;
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn asked(&mut self, d: &Decision) -> Option<Asked> {
        cast::asked(&mut *self.g, &self.book, d.frame)
    }

    /// Passes until a priority decision lists the cast, then casts it and
    /// returns the gift decision.
    fn gift_decision(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority && d.count > 1 {
                for i in 0..d.count {
                    let c = self.code(&d, i);
                    if class_of(c) == class::CAST {
                        let d = decision(self.apply(&d, i));
                        assert_eq!(d.kind, DecisionKind::Choose);
                        assert_eq!(self.asked(&d), Some(Asked::Gift), "the gift is asked");
                        return d;
                    }
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn top_stack(&mut self) -> ObjRef {
        self.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(SEATS))[0];
            ObjRef {
                slot: s,
                incarnation: r.slots[s as usize].incarnation,
            }
        })
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 601.2b, 702.174a: the gift answers are 0 and each opponent in turn
/// order from the caster, live seats only.
#[test]
fn the_gift_answers_are_none_and_each_live_opponent() {
    let mut w = World::new();
    let d = w.gift_decision();
    let caster = d.seat;
    let mut want = vec![0];
    for k in 1..SEATS {
        let s = (usize::from(caster) + k) % SEATS;
        if s != LEFT {
            want.push(s as u32 + 1);
        }
    }
    assert_eq!(d.count, want.len() as u16);
    let got: Vec<u32> = (0..d.count).map(|i| arg_of(w.code(&d, i))).collect();
    assert_eq!(got, want, "seat {LEFT} left: never an answer");
}

/// CR 601.2b, D-ARCH1: a cast rolled back after the promise leaves the facts
/// word 0 (the `Designate`s ride the cast's undo mark).
#[test]
fn a_rolled_back_cast_leaves_the_word_zero() {
    let mut w = World::new();
    let d = w.gift_decision();
    // Promise the first listed opponent (its answer code is seat + 1).
    let o = w.top_stack();
    let slot = usize::from(o.slot);
    let seat = arg_of(w.code(&d, 1));
    let _next = w.apply(&d, 1);
    assert_eq!(w.g.facts[slot], (1 << 8) | (u64::from(seat) << 24));
    let where_it = w.top_stack();
    assert_eq!(where_it.slot, o.slot);
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        let f = cx.top().unwrap();
        assert_eq!(f.kind, FrameKind::Cast);
        cast::abandon(cx, f).unwrap();
    });
    assert_eq!(w.g.facts[slot], 0, "the mark took both Designates back");
    assert_eq!(armed.disarm(), 0);
}
