//! "Target opponent" at four seats (CR 102.2, 115.1c, 601.2c, 608.2b): a spec with
//! `Target::OPPONENTS` offers every live seat but the controller, and a planeswalker beside
//! them for "target opponent or planeswalker". Invented spells only. Every engine call runs
//! armed with zero allocations.
//!
//! Activated and triggered abilities list and check their targets through the same
//! `candidates` and `target::legal` calls as a spell, so the spell tests cover them.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_core::target;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const WALKER: u16 = 9;
use gx_compile::layout::types::PLANESWALKER;
/// "Target opponent".
const OPPONENT: [Target; 1] = [Target::plain(0, Target::OPPONENTS, true)];
/// "Target opponent or planeswalker": players, or a battlefield planeswalker.
const OPPONENT_OR_WALKER: [Target; 1] = [Target::plain(
    1 << 2,
    PLANESWALKER | Target::OPPONENTS,
    true,
)];

struct Book {
    ops: [Op; 4],
    n: usize,
    targets: &'static [Target],
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self { ops, n, targets }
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
        Face {
            types: if card == WALKER { PLANESWALKER } else { 0 },
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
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
    fn leave(&mut self, mask: u8) {
        self.with(|cx| {
            game::leave(cx, mask).unwrap();
        });
    }
    fn put(&mut self, slot: u32, card: u16, seat: u8) -> ObjRef {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }
    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }
    /// Passes until a priority decision that lists a cast, with `{R}` for every seat.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_mana(s);
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
    /// The target decision of the first cast, the caster and the operands of
    /// the candidates (a seat, or `OBJECT_BASE` plus a slot), `walker` first
    /// put onto the battlefield (after the cast is offered, so no
    /// state-based action sees it: a planeswalker holds no loyalty here).
    fn offered(&mut self, walker: bool) -> (Decision, u32, Seen) {
        let d = self.until_cast();
        let caster = u32::from(d.seat);
        if walker {
            self.put(300, WALKER, 0);
        }
        let Outcome::Decision(t) = self.apply(&d, 1) else {
            panic!("no target decision")
        };
        let mut seen = Seen { v: [0; 8], n: 0 };
        for i in 0..t.count.min(8) {
            seen.v[usize::from(i)] = arg_of(self.code(&t, i));
            seen.n = usize::from(i) + 1;
        }
        (t, caster, seen)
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

fn pass_round(w: &mut World, p: Outcome) {
    let mut o = p;
    for _ in 0..4 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        o = w.apply(&d, 0);
    }
}

/// The seats but `caster` and `gone`, ascending, then `extra` when it is not 0.
fn others(caster: u32, gone: u32, extra: u32) -> Seen {
    let mut s = Seen { v: [0; 8], n: 0 };
    for seat in (0..4).filter(|&x| x != caster && x != gone) {
        s.v[s.n] = seat;
        s.n += 1;
    }
    if extra != 0 {
        s.v[s.n] = extra;
        s.n += 1;
    }
    s
}

/// "Target opponent loses 2 life": the three other seats, never the caster; the first is
/// chosen and loses the life.
#[test]
fn a_spell_offers_the_three_opponents_not_the_caster() {
    let mut w = World::new(Book::new("LOSE_LIFE r0, #2\nRET", &OPPONENT));
    let armed = gx_alloc::check::arm();
    let (t, caster, seen) = w.offered(false);
    assert_eq!(seen.all(), others(caster, 9, 0).all());
    assert_eq!(seen.n, 3);
    let first = seen.v[0] as usize;
    let o = w.apply(&t, 0);
    pass_round(&mut w, o);
    assert_eq!(w.life(first), 18);
    assert_eq!(w.life(caster as usize), 20);
    assert_eq!(armed.disarm(), 0);
}

/// One opponent departed (CR 800.4a): two seats are offered.
#[test]
fn a_departed_opponent_is_not_offered() {
    let mut w = World::new(Book::new("LOSE_LIFE r0, #2\nRET", &OPPONENT));
    let armed = gx_alloc::check::arm();
    let gone = 1u32;
    w.leave(1 << gone);
    let (_, caster, seen) = w.offered(false);
    assert_eq!(seen.all(), others(caster, gone, 0).all());
    assert_eq!(seen.n, 2);
    assert_eq!(armed.disarm(), 0);
}

/// "Target opponent or planeswalker": the three opponents and the planeswalker; with one
/// opponent departed, two seats and the planeswalker.
#[test]
fn opponent_or_planeswalker_offers_opponents_and_the_walker() {
    for gone in [9u32, 1] {
        let mut w = World::new(Book::new("RET", &OPPONENT_OR_WALKER));
        let armed = gx_alloc::check::arm();
        if gone < 4 {
            w.leave(1 << gone);
        }
        let (_, caster, seen) = w.offered(true);
        let walker = OBJECT_BASE + 300;
        assert_eq!(seen.all(), others(caster, gone, walker).all());
        assert_eq!(armed.disarm(), 0);
    }
}

/// Legality at resolution (CR 608.2b) is the same test: a seat is a legal target for its
/// opponents and for nobody who is that seat, so a target that has become the controller
/// is illegal then.
#[test]
fn the_controller_is_never_a_legal_target() {
    let mut w = World::new(Book::new("RET", &OPPONENT));
    let armed = gx_alloc::check::arm();
    let spec = OPPONENT[0];
    let legal = |w: &mut World, seat: u32, by: u8| {
        w.with(|cx| target::legal(cx, &spec, seat, (by, 0), 0).unwrap())
    };
    assert!(legal(&mut w, 1, 0));
    assert!(
        !legal(&mut w, 1, 1),
        "an opponent turned into the controller"
    );
    assert!(!legal(&mut w, 0, 0));
    assert!(legal(&mut w, 0, 2));
    assert_eq!(armed.disarm(), 0);
}
