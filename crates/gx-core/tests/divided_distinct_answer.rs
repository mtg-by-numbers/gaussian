//! A divided spell's targets are one instance of the word "target" (CR 115.3, 601.2c):
//! an answer that repeats an earlier target is refused by `resume` even when it is not
//! in the list, and a divided spell with fewer distinct legal targets than targets is
//! not castable. Invented spells only. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, cast, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::{class, code, operand::OBJECT_BASE};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Obj, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const BEAR: u16 = 9;
const IN_PLAY: u8 = 1 << zone_code::BATTLEFIELD;
const FIRST: u32 = 300;
const SECOND: u32 = 301;

/// "Deal 3 damage divided as you choose among two target creatures".
fn pair() -> &'static [Target] {
    Box::leak(Box::new([
        Target::plain(IN_PLAY, CREATURE, false),
        Target::plain(IN_PLAY, CREATURE, false),
    ]))
}

struct Book {
    ops: [Op; 4],
    n: usize,
    targets: &'static [Target],
}

impl Book {
    fn new(text: &str) -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            targets: pair(),
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 2,
            divide: 3,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == BEAR {
            Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            }
        } else {
            Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card != BEAR).then(|| self.spell())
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

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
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
    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let key = mana::key(0, 3, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, 1));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    fn put(&mut self, slot: u32, seat: u8) -> Obj {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(BEAR));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }
    /// `cast::resume` with a raw answer, as the control loop calls it.
    fn resume(&mut self, d: &Decision, action: u32) -> Result<(), StepError> {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            cast::resume(cx, f, *d, action)
        })
    }
    /// The first priority decision that lists a cast (`{R}` for every seat on each
    /// priority), or `None` after a long run of passes.
    fn cast_offered(&mut self) -> Option<Decision> {
        let mut o = self.step();
        for _ in 0..400 {
            let Outcome::Decision(d) = o else { return None };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return Some(d);
                }
                for s in 0..4 {
                    self.add_mana(s);
                }
            }
            o = self.apply(&d, 0);
        }
        None
    }
}

/// CR 115.3, 601.2c: with one creature the divided spell has one distinct choice for
/// two targets, so it is not castable; with two it is.
#[test]
fn one_creature_leaves_the_divided_spell_uncastable() {
    let mut w = World::new(Book::new("RET"));
    let armed = gx_alloc::check::arm();
    w.put(FIRST, 0);
    assert!(w.cast_offered().is_none(), "castable with one creature");
    assert_eq!(armed.disarm(), 0);
    let mut w = World::new(Book::new("RET"));
    w.put(FIRST, 0);
    w.put(SECOND, 0);
    assert!(w.cast_offered().is_some(), "not castable with two");
}

/// A world at the second target decision of a cast with two creatures.
fn at_second_target() -> (World, Decision) {
    let mut w = World::new(Book::new("RET"));
    w.put(FIRST, 0);
    w.put(SECOND, 0);
    let d = w.cast_offered().expect("castable with two creatures");
    let Outcome::Decision(t1) = w.apply(&d, 1) else {
        panic!("no first target decision")
    };
    let Outcome::Decision(t2) = w.apply(&t1, 0) else {
        panic!("no second target decision")
    };
    (w, t2)
}

/// CR 115.3: an answer naming the first target again is refused by `resume`, listed or
/// not; the other creature is accepted.
#[test]
fn resume_refuses_a_repeated_target() {
    let (mut w, t2) = at_second_target();
    let armed = gx_alloc::check::arm();
    let first = class_choose(OBJECT_BASE + FIRST);
    assert!(matches!(w.resume(&t2, first), Err(StepError::OutOfRange)));
    assert!(w.resume(&t2, class_choose(OBJECT_BASE + SECOND)).is_ok());
    assert_eq!(armed.disarm(), 0);
}

/// The engine point `divided-answer-may-repeat` lets the repeat through (debug builds).
#[test]
fn the_engine_point_lets_a_repeat_through() {
    if !gx_state::mutant::LIVE {
        return;
    }
    let (mut w, t2) = at_second_target();
    let first = class_choose(OBJECT_BASE + FIRST);
    let r = gx_state::mutant::with(Some("divided-answer-may-repeat"), || w.resume(&t2, first));
    assert!(r.is_ok(), "the repeat is accepted with the point on");
}

fn class_choose(v: u32) -> u32 {
    code(class::CHOOSE, v)
}
