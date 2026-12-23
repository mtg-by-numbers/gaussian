//! A spell whose target reads the announced X (CR 107.3a, 601.2b, 601.2c, 734):
//! it is castable only if some X the caster can pay leaves a target, and the
//! announcement offers only those X. Invented cards: card 1 is a `{R}` plus
//! `{X}` instant targeting a creature, other cards are battlefield creatures
//! with a given mana value. Every engine call runs armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast::castable;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::arg_of;
use gx_prog::filter::{Atom, Filter, atom, cmp};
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
/// A battlefield creature of mana value `card - 100`.
const BASE: u16 = 100;

struct Book {
    ops: [Op; 8],
    n: usize,
    targets: [Target; 1],
}

impl Book {
    /// "Target creature with mana value X" (`EQ`) or "X or less" (`LE`).
    fn new(code: u8) -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble("RET", &mut ops).unwrap() + 1;
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::MANA_VALUE,
            cmp: code | cmp::X,
            value: 0,
            clauses: 0,
        };
        f.atoms_n = 1;
        let mut t = Target::plain(1 << 2, CREATURE, false);
        t.filter = f.with_reads();
        Self {
            ops,
            n,
            targets: [t],
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            additional: [0; 8],
            targets: &self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 1,
            routine: ROUTINE,
            modes: 0,
            x: 1,
            divide: 0,
            gift: false,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card < BASE {
            return Face::default();
        }
        Face {
            types: CREATURE,
            mana_value: (card - BASE) as u8,
            power: 1,
            toughness: 1,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card < BASE).then(|| self.spell())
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
    /// A creature of mana value `mv` on the battlefield, seat 0's.
    fn creature(&mut self, slot: u32, mv: u16) -> ObjRef {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(BASE + mv));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(0);
        o
    }
    /// Three mana units in `seat`'s pool: the `{R}` and two for X.
    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }
    /// Whether `seat` may cast the spell it is given in hand.
    fn castable(&mut self, seat: u8) -> bool {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::hand(usize::from(seat)), Pos::Bottom);
            let ev = Event::zone_move(b, 310, to, Cause::Create).with_b(1);
            let o = cx.emit_with(&ev, &[]).unwrap();
            castable(cx, seat, o.slot).unwrap()
        })
    }
    /// Passes (entry 0) until a priority decision that lists a cast.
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
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 601.2b, 601.2c, 734: with no creature at all, no X completes the cast,
/// so it is not castable (before: X was unannounced and any X held).
#[test]
fn no_creature_means_not_castable() {
    let mut w = World::new(Book::new(cmp::EQ));
    let armed = gx_alloc::check::arm();
    w.add_mana(0);
    assert!(!w.castable(0));
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2b, 601.2f: a creature whose mana value is more than the caster can
/// pay as X leaves no payable X, so the cast is not offered.
#[test]
fn a_creature_past_the_payable_x_is_not_castable() {
    let mut w = World::new(Book::new(cmp::EQ));
    let armed = gx_alloc::check::arm();
    w.creature(300, 5);
    w.add_mana(0);
    assert!(!w.castable(0), "three units pay X up to 2, not 5");
    assert_eq!(armed.disarm(), 0);
}

/// The same pool and a creature of mana value 2: castable.
#[test]
fn a_creature_at_a_payable_x_is_castable() {
    let mut w = World::new(Book::new(cmp::EQ));
    let mut dry = World::new(Book::new(cmp::EQ));
    let armed = gx_alloc::check::arm();
    w.creature(300, 2);
    w.add_mana(0);
    assert!(w.castable(0));
    // Without the mana for {R} plus X = 2 it is not.
    dry.creature(300, 2);
    assert!(!dry.castable(0));
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2b, 601.2c: the announcement offers only X = 2, the one value that
/// leaves the creature a target ("mana value X"), not 0 and 1.
#[test]
fn the_announcement_offers_only_x_with_a_target() {
    let mut w = World::new(Book::new(cmp::EQ));
    let armed = gx_alloc::check::arm();
    w.creature(300, 2);
    let d = w.until_cast();
    let xd = decision(w.apply(&d, 1));
    assert_eq!(xd.kind, DecisionKind::Choose);
    assert_eq!(xd.count, 1, "X = 2 only");
    assert_eq!(arg_of(w.code(&xd, 0)), 2);
    let t = decision(w.apply(&xd, 0));
    assert_eq!(t.count, 1, "then the creature is the target (601.2c)");
    assert_eq!(armed.disarm(), 0);
}

/// "Mana value X or less" with a creature of mana value 1: every X from 1 up,
/// bounded by what the caster pays (X up to 2), is offered, X = 0 is not.
#[test]
fn x_or_less_offers_the_bits_from_the_bound_up() {
    let mut w = World::new(Book::new(cmp::LE));
    let armed = gx_alloc::check::arm();
    w.creature(300, 1);
    let d = w.until_cast();
    let xd = decision(w.apply(&d, 1));
    assert_eq!(xd.count, 2, "X = 1 and 2");
    assert_eq!(arg_of(w.code(&xd, 0)), 1);
    assert_eq!(arg_of(w.code(&xd, 1)), 2);
    assert_eq!(armed.disarm(), 0);
}
