//! "Another target" (CR 115.3, 601.2c, 608.2b): a later target's filter excludes an
//! earlier target of the same spell. With one creature the spell cannot be cast; with
//! two, the second choice never offers the first; and a stack object's earlier choice
//! is what the resolution recheck compares. Invented spells only. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile_with, fills};
use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::zone_code;
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_core::target;
use gx_ir::filter::{Filter, ObjRef};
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

/// "Destroy target creature and another target creature".
fn pair() -> &'static [Target] {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0))));
    let filter = compile_with(&other, Site::Other, &Subtypes::default(), fills::TARGET)
        .expect("another target compiles");
    let second = Target {
        filter,
        ..Target::plain(IN_PLAY, CREATURE, false)
    };
    let first = Target::plain(IN_PLAY, CREATURE, false);
    Box::leak(Box::new([first, second]))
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
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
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
    /// The operands a target decision lists.
    fn listed(&mut self, t: &Decision) -> Seen {
        let mut seen = Seen { v: [0; 8], n: 0 };
        for i in 0..t.count.min(8) {
            seen.v[usize::from(i)] = arg_of(self.code(t, i));
            seen.n = usize::from(i) + 1;
        }
        seen
    }
    /// The stack object of the cast in progress.
    fn on_stack(&self) -> Obj {
        let z = zone::stack(4);
        let (i, s) = self
            .g
            .slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.zone == z)
            .expect("a spell on the stack");
        Obj {
            slot: i as u16,
            incarnation: s.incarnation,
        }
    }
}

/// The operands a target decision lists, without an allocation.
struct Seen {
    v: [u32; 8],
    n: usize,
}

impl Seen {
    fn all(&self) -> &[u32] {
        &self.v[..self.n]
    }
}

/// CR 115.3: with one creature the only candidate for the second target is the
/// first, which "another" excludes, so the spell cannot be cast (CR 601.2c).
#[test]
fn one_creature_leaves_the_spell_uncastable() {
    let mut w = World::new(Book::new("RET"));
    let armed = gx_alloc::check::arm();
    w.put(FIRST, 0);
    assert!(w.cast_offered().is_none(), "castable with one creature");
    assert_eq!(armed.disarm(), 0);
}

/// With two creatures it can be cast, and the second target decision lists the one
/// the first decision did not choose.
#[test]
fn the_second_choice_excludes_the_first() {
    let mut w = World::new(Book::new("RET"));
    let armed = gx_alloc::check::arm();
    w.put(FIRST, 0);
    w.put(SECOND, 0);
    let d = w.cast_offered().expect("castable with two creatures");
    let Outcome::Decision(t1) = w.apply(&d, 1) else {
        panic!("no first target decision")
    };
    let both = [OBJECT_BASE + FIRST, OBJECT_BASE + SECOND];
    assert_eq!(w.listed(&t1).all(), both);
    let Outcome::Decision(t2) = w.apply(&t1, 0) else {
        panic!("no second target decision")
    };
    assert_eq!(w.listed(&t2).all(), [OBJECT_BASE + SECOND]);
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2b: the resolution recheck reads the targets the stack object chose, so
/// the object chosen for the first target is not a legal second target and the
/// other creature is.
#[test]
fn the_recheck_compares_the_objects_chosen() {
    let mut w = World::new(Book::new("RET"));
    let spec = w.book.targets[1];
    let armed = gx_alloc::check::arm();
    let first = w.put(FIRST, 0);
    let second = w.put(SECOND, 0);
    let d = w.cast_offered().expect("castable with two creatures");
    let Outcome::Decision(t1) = w.apply(&d, 1) else {
        panic!("no first target decision")
    };
    let Outcome::Decision(_t2) = w.apply(&t1, 0) else {
        panic!("no second target decision")
    };
    let q = w.on_stack();
    let legal = |w: &mut World, o: Obj| {
        w.with(|cx| target::legal_from(cx, &spec, o.to_u32(), (0, q.to_u32()), 0, q.to_u32()))
            .unwrap()
    };
    assert!(!legal(&mut w, first), "the first target again");
    assert!(legal(&mut w, second), "the other creature");
    assert_eq!(armed.disarm(), 0);
}
