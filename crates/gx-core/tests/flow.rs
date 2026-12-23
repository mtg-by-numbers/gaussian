//! Conditions, "you may" and intervening "if" in routines (02 "Routine
//! compile", the flow shapes; 05 "A yes or no inside a resolution"; 08 "The
//! trigger-time condition"): an `If` on a count takes each branch (CR
//! 608.2c); `CHOOSE_MAY` asks the controller in the `Resolve` frame, yes
//! runs the step, no skips it, and the resolution finishes (608.2d); a
//! concession while the question is pending leaves the game sound (800.4a);
//! an intervening "if" false when the event occurs puts nothing on the stack,
//! and true then false on resolution does nothing (603.4); `TEST` on a gone
//! target gives false (608.2b). The routines are the ops `gx-compile`'s flow
//! shapes emit. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;
use gx_view::ce::part::features::Features;

use gx_compile::filter::Subtypes;
use gx_core::control::game::{self, Setup};
use gx_core::control::kind::Topic;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect, Players, Target as IrTarget, TargetKind};
use gx_ir::filter::{
    CardType as IrCardType, Filter as IrFilter, ObjRef as IrObjRef, ObjSet as IrObjSet,
    PlayerRef as IrPlayerRef, PlayerSet as IrPlayerSet, Prop as IrProp, Zone as IrZone,
};
use gx_ir::flow::Cond as IrCond;
use gx_ir::value::{Cmp as IrCmp, Value as IrValue};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Cond, On, Spell, Target, Timing, Trigger, cond, seat, this};
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

/// The deck card: an instant that costs nothing, with the book's routine.
const SPELL: u16 = 1;
/// A 2/2 creature.
const BEAR: u16 = 2;
/// An enchantment: "At the beginning of your upkeep, if you control two or
/// more creatures, you gain 2 life."
const WATCH: u16 = 3;
const SPELL_R: u16 = 7;
const WATCH_R: u16 = 40;
use gx_compile::layout::types::CREATURE;
/// 02-signature's zone bit of the battlefield (library 0, hand 1, ...).
const BATTLEFIELD: u128 = 1 << 2;
/// Upkeep's step id (`On::Step`).
const UPKEEP: u8 = 1;

/// Creatures on the battlefield; with `mine`, the ones the context's
/// controller controls (CR 109.5).
fn creatures(mine: bool) -> Filter {
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: if mine { patch::CTRL_EQ } else { patch::NONE },
    };
    f.n = 1;
    f.with_reads()
}

fn ops(text: &str) -> Vec<Op> {
    let mut ops = vec![Op::ZERO; 32];
    let n = assemble(text, &mut ops).expect("the routine assembles");
    ops.truncate(n + 1);
    ops
}

/// The card table: the deck's spell, the bear and the watcher.
struct Book {
    spell: Vec<Op>,
    targets: &'static [Target],
    watch: Vec<Op>,
    /// The constant pool both routines read: one filter at `#0`.
    consts: Vec<u32>,
    /// The watcher's trigger-time condition (`Program::trigger_cond`).
    cond: Cond,
    /// The routine's register byte (`gx_compile::routine::Compiled::regs`,
    /// as `layout` writes it into a `Spell`).
    regs: u8,
}

impl Book {
    fn new(spell: &str, targets: &'static [Target], f: Filter) -> Book {
        let mut consts = vec![0u32; f.words()];
        f.encode(&mut consts);
        // The routine's own intervening "if" (603.4): you control two or
        // more creatures, else `RET`.
        let watch = "COUNT r0, #0\nLE r0, #2, r0\nJUMP_IF r0, #4\nRET\n\
                     GAIN_LIFE ctx.controller, #2\nRET";
        Book {
            spell: ops(spell),
            targets,
            watch: ops(watch),
            consts,
            cond: Cond {
                kind: cond::COUNT,
                filter: creatures(true),
                cmp: gx_prog::filter::cmp::GE,
                value: 2,
            },
            regs: 2,
        }
    }
    /// A book whose spell is `body` as `gx_compile::routine::compile` emits it:
    /// the test then runs the shape the compiler really writes, not a copy.
    fn compiled(body: &Body, targets: &'static [Target]) -> Book {
        let c = gx_compile::routine::compile(body, &Subtypes::default()).expect("it compiles");
        assert_eq!(body.targets.len(), targets.len(), "the body's targets");
        Book {
            spell: c.ops,
            targets,
            watch: ops("RET"),
            consts: c.words,
            cond: Cond::NONE,
            regs: c.regs.max(targets.len() as u8).max(1),
        }
    }
    fn spell_of(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            targets: self.targets,
            ops: &self.spell,
            consts: &self.consts,
            regs: self.regs,
            routine: SPELL_R,
            ..Spell::EMPTY
        }
    }
    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: On::Step(UPKEEP),
            seat: seat::YOU,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.watch,
                consts: &self.consts,
                regs: 1,
                routine: WATCH_R,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, pt) = match card {
            BEAR => (CREATURE, 2),
            WATCH => (1 << 5, 0),
            _ => (0, 0),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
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
        (card == SPELL).then(|| self.spell_of())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_R).then(|| self.spell_of())
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCH && i == 0).then(|| self.watcher())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_R).then(|| self.watcher())
    }
    fn trigger_cond(&self, r: u16) -> Cond {
        if r == WATCH_R { self.cond } else { Cond::NONE }
    }
}

struct Log;
impl FullLog for Log {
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

const DECK: [u16; 20] = [SPELL; 20];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

impl W {
    /// A four-seat game started with `book`, at its first decision.
    fn new(book: Book, seed: u64) -> (W, Decision) {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        let d = decision(w.step());
        (w, d)
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = Log;
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut Log, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut Log, &mut env, d.tag, i)
            .unwrap()
    }
    fn active(&mut self) -> u8 {
        self.g.regions().header.seat_fields[offset_of!(SeatHeader, active)]
    }
    fn life(&mut self, s: u8) -> i32 {
        self.g.regions().seats[usize::from(s)].life
    }
    /// The zone code `o` is in (a `gx_state::zone` battlefield, graveyard, …).
    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }
    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }
    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }
    /// A permanent of `card` owned and controlled by `owner`.
    fn put(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }
    /// Moves `o` to its owner's graveyard outside any effect.
    fn bury(&mut self, o: ObjRef) {
        let owner = self.g.slots[o.slot as usize].owner();
        let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        let ev = Event::zone_move(0, o.to_u32(), to, Cause::Effect);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Log, &ev, &[]).unwrap();
    }
    /// Answers entry 0 from `d` until a priority decision that lists a cast.
    fn until_cast(&mut self, mut d: Decision) -> Decision {
        for _ in 0..2000 {
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("no cast offered");
    }
    /// Passes (entry 0) from `d` until the stack is empty at a priority
    /// decision; each `Choose` decision posed meanwhile goes to `ask`, which
    /// returns the entry to answer. Returns that decision.
    fn resolve(
        &mut self,
        mut d: Decision,
        mut ask: impl FnMut(&mut W, &Decision) -> u16,
    ) -> Decision {
        for _ in 0..200 {
            let i = if d.kind == DecisionKind::Choose {
                ask(self, &d)
            } else {
                0
            };
            d = decision(self.apply(&d, i));
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return d;
            }
        }
        panic!("the resolution never ended");
    }
}

/// The routine `If (count of creatures you control >= 2) { gain 3 } else
/// { lose 1 }`, as `routine::flow` compiles it: the condition's ops, `JUMP_IF`
/// onto the `then` arm, the `otherwise` arm, and a `JUMP` over it.
const IF_COUNT: &str = "COUNT r0, #0\nLE r0, #2, r0\nJUMP_IF r0, #5\n\
                        LOSE_LIFE ctx.controller, #1\nJUMP #6\n\
                        GAIN_LIFE ctx.controller, #3\nRET";

/// Casts the deck's spell with `bears` bears under its caster and resolves
/// it; returns the caster's life before and after. Armed.
fn cast_if(bears: usize) -> (i32, i32) {
    let (mut w, d) = W::new(Book::new(IF_COUNT, &[], creatures(true)), 41);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast(d);
    let me = d.seat;
    for _ in 0..bears {
        w.put(BEAR, me);
    }
    // A bear of another seat is not counted ("you control", CR 109.5).
    w.put(BEAR, (me + 1) % 4);
    let before = w.life(me);
    let p = decision(w.apply(&d, 1));
    w.resolve(p, |_, _| 0);
    let after = w.life(me);
    assert_eq!(armed.disarm(), 0);
    (before, after)
}

/// CR 608.2c: the condition is tested as the instruction runs; true takes
/// the `then` branch, false the `otherwise` branch, never both.
#[test]
fn an_if_on_a_count_takes_each_branch() {
    let (b, a) = cast_if(2);
    assert_eq!(a, b + 3, "two creatures: the then branch");
    let (b, a) = cast_if(1);
    assert_eq!(a, b - 1, "one creature: the otherwise branch");
}

/// "You may gain 3 life. Gain 1 life.", as `routine::flow` compiles it.
const MAY: &str = "CHOOSE_MAY r0, ctx.controller\nJUMP_IF_NOT r0, #3\n\
                   GAIN_LIFE ctx.controller, #3\nGAIN_LIFE ctx.controller, #1\nRET";

/// Casts the "you may" spell and answers its question with `yes`; returns
/// the life change and the questions posed. Armed.
fn cast_may(yes: bool) -> (i32, u32) {
    let (mut w, d) = W::new(Book::new(MAY, &[], creatures(true)), 42);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast(d);
    let me = d.seat;
    let before = w.life(me);
    let p = decision(w.apply(&d, 1));
    let mut asked = 0;
    let end = w.resolve(p, |w, q| {
        asked += 1;
        assert_eq!(q.seat, me, "the controller decides (608.2d)");
        assert_eq!(q.topic, Topic::YesNo);
        assert_eq!(q.count, 2, "no and yes");
        assert_eq!(w.posing(q), Some(FrameKind::Choose));
        u16::from(yes)
    });
    assert!(end.count > 0);
    let after = w.life(me);
    assert_eq!(armed.disarm(), 0);
    (after - before, asked)
}

/// CR 608.2d: the controller is asked inside the resolution; yes performs
/// the step, no skips it, and the rest of the resolution runs either way.
#[test]
fn may_asks_the_controller_and_the_resolution_finishes() {
    assert_eq!(cast_may(true), (4, 1), "yes: the step and the rest");
    assert_eq!(cast_may(false), (1, 1), "no: only the rest");
}

/// CR 800.4a, 608.2d: the controller concedes while the question is
/// pending. The spell leaves with it, the frames unwind, and the game goes
/// on with no decision asked of the departed seat and none empty.
#[test]
fn a_concession_while_may_is_pending_leaves_the_game_sound() {
    let (mut w, d) = W::new(Book::new(MAY, &[], creatures(true)), 43);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast(d);
    let me = d.seat;
    let mut q = decision(w.apply(&d, 1));
    for _ in 0..50 {
        if q.kind == DecisionKind::Choose {
            break;
        }
        q = decision(w.apply(&q, 0));
    }
    assert_eq!(
        (q.kind, q.seat, q.topic),
        (DecisionKind::Choose, me, Topic::YesNo)
    );
    w.with(|cx| assert!(game::leave(cx, 1 << me).unwrap()));
    let mut o = w.step();
    assert_eq!(w.stack_len(), 0, "the spell left with its controller");
    for _ in 0..300 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, me);
        assert!(x.count > 0, "a decision with no action: {x:?}");
        o = w.apply(&x, 0);
    }
    assert_eq!(armed.disarm(), 0);
}

/// Plays from `d` to the first decision of `seat`'s turn (its upkeep).
fn to_turn_of(w: &mut W, mut d: Decision, seat: u8) -> Decision {
    for _ in 0..3000 {
        if w.active() == seat && d.kind == DecisionKind::Priority {
            return d;
        }
        d = decision(w.apply(&d, 0));
    }
    panic!("seat {seat}'s turn never came");
}

/// Passes from `d` until the turn after `seat`'s begins.
fn past_turn_of(w: &mut W, mut d: Decision, seat: u8) {
    for _ in 0..3000 {
        if w.active() != seat {
            return;
        }
        d = decision(w.apply(&d, 0));
    }
    panic!("seat {seat}'s turn never ended");
}

/// A game where the next seat to take a turn has the watcher and `bears`
/// bears: at the first priority of its upkeep, with that seat.
fn upkeep_with(bears: usize) -> (W, Decision, u8, Vec<ObjRef>) {
    let (mut w, d) = W::new(Book::new("RET", &[], creatures(true)), 44);
    let me = (w.active() + 1) % 4;
    w.put(WATCH, me);
    let list = (0..bears).map(|_| w.put(BEAR, me)).collect();
    let d = to_turn_of(&mut w, d, me);
    (w, d, me, list)
}

/// CR 603.4: the condition is false when the upkeep begins (one creature),
/// so the ability does not trigger: nothing goes on the stack and no life
/// is gained.
#[test]
fn an_intervening_if_false_at_the_event_puts_nothing_on_the_stack() {
    let (mut w, d, me, _) = upkeep_with(1);
    let armed = gx_alloc::check::arm();
    assert_eq!(w.stack_len(), 0, "it did not trigger");
    let before = w.life(me);
    past_turn_of(&mut w, d, me);
    assert_eq!(w.life(me), before);
    assert_eq!(armed.disarm(), 0);
}

/// CR 603.4: true when the upkeep begins (two creatures), so it triggers;
/// one creature leaves before it resolves, so it does nothing. With both
/// kept it gains the life.
#[test]
fn an_intervening_if_true_then_false_on_resolution_does_nothing() {
    for keep in [true, false] {
        let (mut w, d, me, bears) = upkeep_with(2);
        let armed = gx_alloc::check::arm();
        assert_eq!(w.stack_len(), 1, "it triggered");
        if !keep {
            w.bury(bears[0]);
        }
        let before = w.life(me);
        w.resolve(d, |_, _| 0);
        let gain = if keep { 2 } else { 0 };
        assert_eq!(w.life(me), before + gain, "kept both: {keep}");
        assert_eq!(armed.disarm(), 0);
    }
}

const CREATURE_THEN_PLAYER: [Target; 2] = [
    Target::plain(1 << 2, CREATURE, false),
    Target::plain(0, 0, true),
];

/// "If target creature is a creature, target player... you gain 5", as
/// `TEST r2, #0, r0` (608.2b: a gone target's `TEST` gives 0, so the `then`
/// arm is not jumped to).
const TEST_TARGET: &str = "TEST r2, #0, r0\nJUMP_IF r2, #3\nJUMP #4\n\
                           GAIN_LIFE ctx.controller, #5\nRET";

/// CR 608.2b: `TEST` on a target that left gives false; the spell still
/// resolves (its other target is legal) and the step is skipped. With the
/// target still there it gives true.
#[test]
fn test_on_a_gone_target_gives_false() {
    for gone in [false, true] {
        let book = Book::new(TEST_TARGET, &CREATURE_THEN_PLAYER, creatures(false));
        let (mut w, d) = W::new(book, 45);
        let armed = gx_alloc::check::arm();
        // The only creature, so a cast is offered and it is the target.
        let bear = w.put(BEAR, 0);
        let d = w.until_cast(d);
        let me = d.seat;
        let t0 = decision(w.apply(&d, 1));
        assert_eq!(t0.topic, Topic::Target);
        let t1 = decision(w.apply(&t0, 0));
        let p = decision(w.apply(&t1, 0));
        if gone {
            w.bury(bear);
        }
        let before = w.life(me);
        w.resolve(p, |_, _| 0);
        let gain = if gone { 0 } else { 5 };
        assert_eq!(w.life(me), before + gain, "target gone: {gone}");
        assert_eq!(armed.disarm(), 0);
    }
}

/// A `CHOOSE_MAY` inside an open batch is refused (a suspension would split
/// the batch, D4): the spell does not resolve into a half batch.
#[test]
fn may_inside_an_open_batch_is_refused() {
    let text = "BATCH_OPEN\nCHOOSE_MAY r0, ctx.controller\nBATCH_CLOSE\nRET";
    let (mut w, d) = W::new(Book::new(text, &[], creatures(true)), 46);
    let d = w.until_cast(d);
    let p = decision(w.apply(&d, 1));
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut o = Ok(Outcome::Decision(p));
    for _ in 0..20 {
        let Ok(Outcome::Decision(x)) = o else { break };
        o = apply::<Full, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut Log, &mut env, x.tag, 0);
    }
    assert!(o.is_err(), "the open batch is refused: {o:?}");
}

/// A creature target and a player target: the creature can leave before the
/// spell resolves while the player keeps it from being removed with none
/// legal (CR 608.2b).
fn creature_then_player() -> Vec<IrTarget> {
    vec![
        IrTarget {
            kind: TargetKind::Object(IrZone::Battlefield),
            filter: IrFilter::Type(IrCardType::Creature),
            players: Players::All,
        },
        IrTarget {
            kind: TargetKind::Player,
            filter: IrFilter::Any,
            players: Players::All,
        },
    ]
}

/// CR 608.2b, 608.2c: "if target creature's power is 1 or more, you gain 5
/// life", compiled by `gx_compile::routine::compile`. With the creature
/// target gone its power cannot be determined, the condition's register is
/// dead, and the guarded branch does not run: the spell gains nothing. With
/// the target there it does.
#[test]
fn an_if_whose_condition_reads_a_gone_target_does_nothing() {
    let body = Body {
        targets: creature_then_player(),
        effects: vec![Effect::If {
            cond: IrCond::Compare(
                IrValue::Expr(Box::new(Expr::Of(IrProp::Power, IrObjRef::Target(0)))),
                IrCmp::Ge,
                IrValue::Fixed(1),
            ),
            then: vec![Effect::GainLife(
                IrPlayerSet::One(IrPlayerRef::You),
                IrValue::Fixed(5),
            )],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    for gone in [false, true] {
        let book = Book::compiled(&body, &CREATURE_THEN_PLAYER);
        let (mut w, d) = W::new(book, 47);
        let armed = gx_alloc::check::arm();
        // The only creature, so a cast is offered and it is the target.
        let bear = w.put(BEAR, 0);
        let d = w.until_cast(d);
        let me = d.seat;
        let t0 = decision(w.apply(&d, 1));
        assert_eq!(t0.topic, Topic::Target);
        let t1 = decision(w.apply(&t0, 0));
        let p = decision(w.apply(&t1, 0));
        if gone {
            w.bury(bear);
        }
        let before = w.life(me);
        w.resolve(p, |_, _| 0);
        let gain = if gone { 0 } else { 5 };
        assert_eq!(w.life(me), before + gain, "target gone: {gone}");
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 608.2b: "destroy each creature with power less than or equal to target
/// creature's power", compiled by `gx_compile::routine::compile`. The loop's
/// guard compares against a number read from the target, so with the target
/// gone the guard is dead and no member is destroyed; with the target there
/// the 2/2 bystander is.
#[test]
fn a_loop_guard_whose_number_reads_a_gone_target_does_nothing() {
    let body = Body {
        targets: creature_then_player(),
        effects: vec![Effect::Destroy(IrObjSet::Zone {
            zone: IrZone::Battlefield,
            players: None,
            filter: IrFilter::AllOf(vec![
                IrFilter::Permanent,
                IrFilter::Type(IrCardType::Creature),
                IrFilter::Compare(
                    IrProp::Power,
                    IrCmp::Le,
                    IrValue::Expr(Box::new(Expr::Of(IrProp::Power, IrObjRef::Target(0)))),
                ),
            ]),
        })],
        ..Default::default()
    };
    for gone in [false, true] {
        let book = Book::compiled(&body, &CREATURE_THEN_PLAYER);
        let (mut w, d) = W::new(book, 48);
        let armed = gx_alloc::check::arm();
        let bear = w.put(BEAR, 0);
        let d = w.until_cast(d);
        let me = d.seat;
        let t0 = decision(w.apply(&d, 1));
        assert_eq!(t0.topic, Topic::Target);
        let t1 = decision(w.apply(&t0, 0));
        // A 2/2 the spell does not target: it enters once the targets are
        // fixed, so it is a plain member of the loop.
        let bystander = w.put(BEAR, me);
        let p = decision(w.apply(&t1, 0));
        if gone {
            w.bury(bear);
        }
        w.resolve(p, |_, _| 0);
        let want = if gone {
            zone::battlefield(n4::N)
        } else {
            zone::graveyard(usize::from(me))
        };
        assert_eq!(w.zone_of(bystander), want, "target gone: {gone}");
        assert_eq!(armed.disarm(), 0);
    }
}
