//! Cast stages 1 and 3 through `step` and `apply` (05 "Flow", "Divide at
//! cast"; CR 601.2b, 601.2d, 601.2f, 107.3a, 700.2a): modes, X and divided
//! shares, each written by `StackWord` into the choice pool or the stack
//! object's `cast_x`, and freed when the spell leaves the stack. Every run
//! is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::cast::share_of;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const PLAYER: Target = Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
};
const ONE: [Target; 1] = [PLAYER];
const TWO: [Target; 2] = [PLAYER, PLAYER];

/// Every card is the same `{R}` spell; the test sets modes, X and divide.
struct Book {
    ops: [Op; 8],
    n: usize,
    cost: [u8; 8],
    targets: &'static [Target],
    modes: u8,
    /// How many `{X}` the cost has.
    x: u8,
    divide: u16,
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets,
            modes: 0,
            x: 0,
            divide: 0,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            additional: [0; 8],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 2,
            routine: ROUTINE,
            modes: self.modes,
            x: self.x,
            divide: self.divide,
            gift: false,
        }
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
    /// The position after answer `i`. Which mana pays the cost is taken as the engine would
    /// (CR 118.3a).
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut o = self.apply_one(d, i);
        while let Outcome::Decision(q) = o
            && q.kind == DecisionKind::Choose
            && self.with(|cx| cx.frame(q.frame)).is_some_and(|f| {
                f.kind == FrameKind::Cast && f.pc == gx_core::control::cast::stage::PAY
            })
        {
            o = self.apply_one(&q, 0);
        }
        o
    }
    fn apply_one(&mut self, d: &Decision, i: u16) -> Outcome {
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
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }
    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }
    fn stack_len(&self) -> usize {
        let z = &self.g.zones[zone::stack(4) as usize];
        z.len as usize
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

fn top(w: &mut World) -> ObjRef {
    w.with(|cx| {
        let r = cx.g.regions();
        let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
        ObjRef {
            slot: s,
            incarnation: r.slots[s as usize].incarnation,
        }
    })
}

fn pass_round(w: &mut World, p: Decision) -> Decision {
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    decision(o)
}

fn choices_free(w: &World) -> bool {
    w.g.choices_free == St::EMPTY.choices_free
}

/// X (CR 107.3a, 601.2b, 601.2f): the caster is offered every X the pool
/// pays on top of `{R}`, 0 to units - 1; the largest is locked into the
/// total and the pool is emptied; at resolution `ctx.x` reads it.
#[test]
fn x_is_announced_paid_and_read_at_resolution() {
    let mut book = Book::new("LOSE_LIFE r0, ctx.x\nRET", &ONE);
    book.x = 1;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat as usize;
    let units = w.pool_units(seat) as u16;
    let xd = decision(w.apply(&d, 1));
    assert_eq!(xd.kind, DecisionKind::Choose);
    assert_eq!(xd.count, units, "X from 0 to every unit but the {{R}}");
    let x = xd.count - 1;
    assert_eq!(arg_of(w.code(&xd, x)), u32::from(x));
    let t = decision(w.apply(&xd, x));
    assert_eq!(t.count, 4, "then the targets (601.2c)");
    let p = decision(w.apply(&t, 2));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 0, "X + {{R}} paid");
    let o = top(&mut w);
    assert_eq!(w.g.slots[o.slot as usize].cast_x, x);
    let _ = pass_round(&mut w, p);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.life(2), 20 - x as i32);
    assert_eq!(armed.disarm(), 0);
}

/// Modes (CR 700.2a, 601.2b): one `CHOOSE` per mode before the targets;
/// the chosen mode's bit is the run's mode word; the run is freed when the
/// spell resolves.
#[test]
fn a_mode_is_chosen_before_targets_and_freed_after() {
    let mut book = Book::new("LOSE_LIFE r0, #1\nRET", &ONE);
    book.modes = 3;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let m = decision(w.apply(&d, 1));
    assert_eq!((m.kind, m.count), (DecisionKind::Choose, 3));
    let t = decision(w.apply(&m, 2));
    assert_eq!(t.count, 4);
    let o = top(&mut w);
    let at = w.g.slots[o.slot as usize].choice_at;
    let first = (at as usize & 0x7ff) - 1;
    assert_eq!(w.g.choices[first], 1 << 2, "mode 2 chosen");
    let p = decision(w.apply(&t, 1));
    let _ = pass_round(&mut w, p);
    assert_eq!(w.life(1), 19);
    assert!(choices_free(&w), "the run is freed (608.2n)");
    assert_eq!(armed.disarm(), 0);
}

/// Divide at cast (CR 601.2d): 3 among two targets. The first target is
/// offered 1 or 2 (one is kept for the second), the second exactly what is
/// left, so the total is exact; the shares stay by index on the object.
#[test]
fn divided_shares_add_up_and_stay_on_the_object() {
    let mut book = Book::new("RET", &TWO);
    book.divide = 3;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let t0 = decision(w.apply(&d, 1));
    let t1 = decision(w.apply(&t0, 1));
    let s0 = decision(w.apply(&t1, 2));
    assert_eq!((s0.kind, s0.count), (DecisionKind::Choose, 2), "1 or 2");
    assert_eq!(arg_of(w.code(&s0, 1)), 2);
    let s1 = decision(w.apply(&s0, 1));
    assert_eq!(s1.count, 1, "the rest: 1");
    assert_eq!(class_of(w.code(&s1, 0)), class::CHOOSE);
    assert_eq!(arg_of(w.code(&s1, 0)), 1);
    let p = decision(w.apply(&s1, 0));
    assert_eq!(p.kind, DecisionKind::Priority);
    let o = top(&mut w);
    let shares = w.with(|cx| [share_of(cx.g, o, 0), share_of(cx.g, o, 1)]);
    assert_eq!(shares, [2, 1]);
    let _ = pass_round(&mut w, p);
    assert_eq!(w.stack_len(), 0);
    assert!(choices_free(&w));
    assert_eq!(armed.disarm(), 0);
}

/// The chosen mode is read at resolution (CR 601.2b, 700.2a; 02 `MODE`):
/// mode 2 of three is the mode word `1 << 2`, so the target loses 4.
#[test]
fn the_mode_is_read_at_resolution() {
    let mut book = Book::new("MODE r3\nLOSE_LIFE r0, r3\nRET", &ONE);
    book.modes = 3;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let m = decision(w.apply(&d, 1));
    let t = decision(w.apply(&m, 2));
    let p = decision(w.apply(&t, 1));
    let _ = pass_round(&mut w, p);
    assert_eq!(w.life(1), 16, "the mode word 4");
    assert_eq!(armed.disarm(), 0);
}

/// Divided damage at resolution (CR 601.2d, 120.3a; 02 `TARGET_SHARE`): 3
/// divided 2 and 1 between two players, each dealt its own share, in one
/// batch (07 "Damage").
#[test]
fn divided_damage_reads_each_share_at_resolution() {
    let mut book = Book::new(
        "TARGET_SHARE r3, #0\nTARGET_SHARE r4, #1\nBATCH_OPEN\nDEAL_DAMAGE ctx.self, r0, r3\n\
         DEAL_DAMAGE ctx.self, r1, r4\nBATCH_CLOSE\nRET",
        &TWO,
    );
    book.divide = 3;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let t0 = decision(w.apply(&d, 1));
    let seat = |s: u32| gx_core::legal::code(gx_core::legal::class::CHOOSE, s);
    let t1 = decision(w.apply(&t0, 1));
    // CR 115.3: one instance of "target", so the first target (seat 1) is not offered again.
    let c1 = [0, 1, 2].map(|i| w.code(&t1, i));
    assert!(!c1.contains(&seat(1)), "seat 1 chosen once: {c1:?}");
    assert_eq!(c1[1], seat(2), "seat 2 is the second option");
    let s0 = decision(w.apply(&t1, 1));
    let s1 = decision(w.apply(&s0, 1));
    let p = decision(w.apply(&s1, 0));
    let _ = pass_round(&mut w, p);
    assert_eq!(w.stack_len(), 0);
    assert_eq!((w.life(1), w.life(2)), (18, 19), "shares 2 and 1");
    assert_eq!(armed.disarm(), 0);
}

/// A cast without paying its mana cost announces X as 0 only (CR 107.3b,
/// 118.9; F24): the X decision lists one value, however much mana the
/// caster could make.
#[test]
fn a_free_cast_announces_x_as_zero() {
    let mut book = Book::new("LOSE_LIFE r0, ctx.x\nRET", &ONE);
    book.x = 1;
    let mut w = World::new(book);
    let d = w.until_cast();
    let seat = d.seat;
    let slot = gx_core::control::cast::split(arg_of(w.code(&d, 1))).0;
    assert!(w.pool_units(usize::from(seat)) > 1, "mana for an X above 0");
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        let inc = cx.g.regions().slots[usize::from(slot)].incarnation;
        let card = ObjRef {
            slot,
            incarnation: inc,
        };
        // The priority decision is answered (its frame bytes kept): a
        // routine casts the card.
        let pass = gx_core::legal::code(gx_core::legal::class::PASS, 0);
        let keep = cx.read(0, 4) as u32;
        let ev = Event::new(K::ChoiceMade, 0).with_a(pass).with_b(keep);
        cx.emit_with(&ev, &[]).unwrap();
        gx_core::control::cast::begin_resolving(cx, seat, card, true).unwrap();
    });
    let xd = decision(w.step());
    assert_eq!(xd.kind, DecisionKind::Choose);
    assert_eq!(xd.count, 1, "only X = 0 when the cost is not paid");
    assert_eq!(arg_of(w.code(&xd, 0)), 0);
    assert_eq!(armed.disarm(), 0);
}

/// Casts a `{R}` spell whose cost has `n` `{X}` (CR 107.3a, 601.2f) with the
/// X choice `pick`, returning the world, the X announced, the mana the caster
/// paid and the stack object.
fn cast_xs(n: u8, pick: impl FnOnce(u16) -> u16) -> (World, u16, u32, ObjRef) {
    let mut book = Book::new("LOSE_LIFE r0, ctx.x\nRET", &ONE);
    book.x = n;
    let mut w = World::new(book);
    let d = w.until_cast();
    // Mana for an X of 2 on two `{X}`: 3 units more each time.
    w.add_mana(d.seat);
    w.add_mana(d.seat);
    let units = w.pool_units(d.seat as usize);
    let xd = decision(w.apply(&d, 1));
    assert_eq!(xd.kind, DecisionKind::Choose);
    let max = (units - 1) / u32::from(n);
    assert_eq!(
        u32::from(xd.count),
        max + 1,
        "X from 0 to (units - 1) / {n}"
    );
    let i = pick(xd.count);
    let x = arg_of(w.code(&xd, i)) as u16;
    assert_eq!(x, i, "X is listed from 0");
    let t = decision(w.apply(&xd, i));
    let p = decision(w.apply(&t, 2));
    assert_eq!(p.kind, DecisionKind::Priority);
    let o = top(&mut w);
    assert_eq!(w.g.slots[o.slot as usize].cast_x, x);
    let paid = units - w.pool_units(d.seat as usize);
    (w, x, paid, o)
}

/// `{X}{X}` with X = 2 pays 4 for the Xs (CR 107.3a, 601.2f): the pool
/// loses `{R}` and 4 more.
#[test]
fn two_xs_at_two_cost_four() {
    let (_, x, paid, _) = cast_xs(2, |_| 2);
    assert_eq!((x, paid), (2, 1 + 4));
}

/// `{X}{X}{X}` with X = 1 pays 3 for the Xs (CR 107.3a, 601.2f).
#[test]
fn three_xs_at_one_cost_three() {
    let (_, x, paid, _) = cast_xs(3, |_| 1);
    assert_eq!((x, paid), (1, 1 + 3));
}

/// On the stack a `{X}{X}` spell's mana value counts X twice (CR 202.3e):
/// X = 2 adds 4 to the face's 0.
#[test]
fn two_xs_at_two_count_four_in_the_stack_mana_value() {
    let (mut w, x, _, o) = cast_xs(2, |_| 2);
    assert_eq!(x, 2);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    env.derive
        .pull(&*w.g, &mut *w.d, gx_view::derive::ViewId::Chars)
        .unwrap();
    let ch = gx_view::chars::get(&gx_view::derive::Buffer::view(&*w.d), usize::from(o.slot))
        .expect("chars entry");
    assert_eq!(ch.mana_value, 4);
}

/// CR 107.3a, 121.4, 601.2b, 601.2f, 601.2h: wide X = 1198 on `{X}{U}{U}`
/// with 1200 `{U}` lists, locks, pays, and resolves `DRAW` in bounded work.
#[test]
fn wide_x_above_u8_announces_pays_and_resolves_draw() {
    let mut book = Book::new("DRAW r0, ctx.x\nRET", &ONE);
    (book.cost, book.x) = ([0, 2, 0, 0, 0, 0, 0, 0], 1);
    let mut w = World::new(book);
    let mut d = decision(w.step());
    while !(d.kind == DecisionKind::Priority && d.count > 1) {
        if d.kind == DecisionKind::Priority {
            w.with(|cx| {
                let (b, k) = (cx.batch().unwrap(), mana::key(0, 1, mana::GENERIC));
                for n in [255, 255, 255, 255, 180] {
                    let ev = Event::new(K::AddMana, b).with_seat((d.seat + 1) % 4);
                    cx.emit_with(&ev.with_c(mana::word(k, n)), &[]).unwrap();
                }
            });
        }
        d = decision(w.apply(&d, 0));
    }
    let (seat, tgt) = (d.seat, (d.seat + 1) % 4);
    let lib = u32::from(w.g.zones[zone::library(usize::from(tgt)) as usize].len);
    let armed = gx_alloc::check::arm();
    let xd = decision(w.apply(&d, 1));
    assert_eq!((xd.count, arg_of(w.code(&xd, 1198))), (1199, 1198));
    let td = decision(w.apply(&xd, 1198));
    let mut cur = decision(w.apply(&td, u16::from(tgt)));
    assert_eq!(w.g.slots[usize::from(top(&mut w).slot)].cast_x, 1198);
    assert_eq!(w.pool_units(usize::from(seat)), 0);
    struct CountDraws(u32);
    impl FullLog for CountDraws {
        fn append(&mut self, ev: &Event) {
            self.0 += u32::from(ev.kind == K::Draw as u8);
        }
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
    let mut log = CountDraws(0);
    for _ in 0..4 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let r = apply::<gx_state::journal::Full, _, St, StoreRng>(
            &mut w.g, &mut w.d, &mut log, &mut env, cur.tag, 0,
        );
        cur = decision(r.unwrap());
    }
    assert_eq!((w.stack_len(), log.0, armed.disarm()), (0, lib + 1, 0));
    assert_ne!(w.g.header.seat_fields[4] & (1 << tgt), 0);
}
