//! Runtime execution of compiled player poison counter placement, reads,
//! Corrupted statics, Corrupted casting reductions, and CR 704.5c poison loss
//! at four seats (CR 122.1f, 122.6, 601.2f, 611.3a, 704.5c, 800.4a).

gx_alloc::install!();

use gx_compile::casting::{self, Rows as CastRows};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_compile::routine::{Compiled, compile};
use gx_compile::statics::{cond as scond, row as static_row};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, cast, step, turn};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::legal::{self, Sink, class, code};
use gx_ir::arith::Expr;
use gx_ir::casting::Casting as IrCasting;
use gx_ir::change::Change;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::Casting;
use gx_prog::op::d02_ir_program_filters::{Op, signature_keywords as kw};
use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::{Event, EventKind as K, counter, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Static, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, ViewId};

const STUB_BODY: u16 = 2;
const STUB_DRAW: u16 = 3;
const BLUE_TWO: Pips = [0, 1, 0, 0, 0, 0, 0, 2];
const STATICS: [Static; 1] = [Static { routine: 20, parts: 1, zones: 0 }];

struct Book {
    ret: [Op; 2],
    reduce: [Casting; 1],
    cond: u8,
    arg: (u16, u8),
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        gx_prog::op::assemble("RET", &mut ret).unwrap();
        let (st, mut rows) = (Subtypes::default(), CastRows::default());
        let corrupted = Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Value::Fixed(3));
        let red = IrCasting::If(Box::new(corrupted), Box::new(IrCasting::ReduceSelf(vec![(None, 2)])));
        casting::row(&red, &st, &mut rows).unwrap();
        let sr = static_row(
            &StaticAbility {
                scope: Scope::This,
                changes: vec![Change::GrantKeyword(Keyword::Deathtouch)],
                cond: Some(StaticCond::OpponentCountersAtLeast(Counter::Poison, 3)),
            },
            &st,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(sr.cond, scond::OPPONENT_SEAT_COUNTERS);
        Self { ret, reduce: [rows.records[0]], cond: sr.cond, arg: sr.arg }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        match c {
            STUB_BODY => Face { types: CREATURE, power: 2, toughness: 2, name: 2, ..Face::default() },
            STUB_DRAW => Face { types: SORCERY, name: 3, ..Face::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        if c == STUB_BODY { &STATICS } else { &[] }
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        (r == 20 && i == 0).then_some(Part {
            ext: 0, layer: layer::L6, op: CeOp::AddKeywords, arg: kw::DEATHTOUCH,
            p: 0, t: 0, from_regs: false, cda: false, filter: Filter::SELF,
        })
    }
    fn has_static_conds(&self) -> bool { true }
    fn has_dynamic_static_conds(&self) -> bool { true }
    fn static_cond(&self, c: u16, _: u8, i: u8) -> u8 {
        if c == STUB_BODY && i == 0 { self.cond } else { 0 }
    }
    fn static_cond_arg(&self, c: u16, _: u8, i: u8) -> (u16, u8) {
        if c == STUB_BODY && i == 0 { self.arg } else { (0, 0) }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == STUB_DRAW).then_some(Spell {
            cost: BLUE_TWO, timing: Timing::Sorcery, ops: &self.ret, regs: 1, routine: 103, ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 103).then(|| self.spell(STUB_DRAW, 0).unwrap())
    }
    fn has_casting(&self) -> bool { true }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        if c == STUB_DRAW { &self.reduce } else { &[] }
    }
}

struct World { g: Box<St>, d: Box<Dv>, x: Box<Scratch>, book: Book, next_slot: u32 }

impl World {
    fn new() -> Self {
        let mut w = Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), book: Book::new(), next_slot: 100 };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        w.g.turn_plan.cursor = gx_core::control::step::id::MAIN1;
        w.g.turn_plan.turn_no = 1;
        w.g.header.seat_fields[0] = 4;
        for s in w.g.seats.iter_mut() { s.life = 20; }
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn emit(&mut self, ev: impl FnOnce(u16) -> Event) -> gx_state::store::ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }
    fn put(&mut self, card: u16, seat: u8, z: u8) -> usize {
        let slot = self.next_slot;
        self.next_slot += 1;
        let o = self.emit(|b| Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(u32::from(card) | u32::from(seat) << 24));
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        usize::from(o.slot)
    }
    fn add_poison(&mut self, seat: u8, n: u32) {
        self.emit(|b| Event::new(K::AddCounters, b).with_seat(seat).with_c(u32::from(counter::POISON) | n << 8));
    }
    fn run(&mut self, c: &Compiled, ctl: u8) {
        let (mut staged, mut payload, mut rng) = ([Event::ZERO; 32], [0u16; 64], StoreRng);
        let mut ex = Exec::new(Context::seats(ctl, ctl), Work { staged: &mut staged, payload: &mut payload, derive: PullCx::new(&self.book, &mut *self.x) });
        ex.run::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut rng, &Routine { ops: &c.ops, consts: &c.words }, 1024).unwrap();
    }
    fn can_cast(&mut self, d: &Decision, slot: usize) -> bool {
        let want = code(class::CAST, cast::operand(slot as u16, 0, 0));
        let mut buf = [0u32; 32];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = Sink::all(&mut buf);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        buf[..n.min(32)].contains(&want)
    }
    fn has_deathtouch(&mut self, slot: usize) -> bool {
        PullCx::new(&self.book, &mut *self.x).pull(&*self.g, &mut *self.d, ViewId::Chars).unwrap();
        chars::keywords(&chars::get(&self.d.view(), slot).unwrap()) & kw::DEATHTOUCH != 0
    }
}

/// CR 122.1f, 704.5c: compiled `PutPlayerCounters`, `OpponentCounters`, `PlayerCounters`, and poison SBA.
#[test]
fn compiled_poison_put_read_corrupted_and_sba() {
    let mut w = World::new();
    let give = compile(&Body {
        effects: vec![Effect::PutPlayerCounters { players: PlayerSet::Opponents(PlayerRef::You), counter: Counter::Poison, count: Value::Fixed(2) }],
        ..Body::default()
    }, &Subtypes::default()).unwrap();
    w.run(&give, 0);
    assert_eq!((w.g.seats[0].poison, w.g.seats[1].poison, w.g.seats[2].poison), (0, 2, 2));

    w.add_poison(0, 3);
    let check = compile(&Body {
        effects: vec![Effect::If {
            cond: Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Value::Fixed(3)),
            then: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Expr(Box::new(Expr::PlayerCounters(Counter::Poison, PlayerSet::Opponents(PlayerRef::You)))))],
            otherwise: vec![Effect::LoseLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
        }],
        ..Body::default()
    }, &Subtypes::default()).unwrap();
    w.run(&check, 0);
    assert_eq!(w.g.seats[0].life, 19);

    w.add_poison(1, 1);
    w.run(&check, 0);
    assert_eq!(w.g.seats[0].life, 26);

    w.add_poison(1, 7);
    let cand = gx_view::sba_cand::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).unwrap();
    assert_ne!(cand.seats(gx_view::sba_cand::SeatCheck::Poison) & (1 << 1), 0);
}

/// CR 122.1f, 611.3a, 601.2f, 800.4a: Corrupted static and casting reduction track opponent poison and departure.
#[test]
fn corrupted_static_and_casting_reduction_live_updates() {
    let mut w = World::new();
    let bf_slot = w.put(STUB_BODY, 0, zone::battlefield(4));
    let hand_slot = w.put(STUB_DRAW, 0, zone::hand(0));
    w.emit(|b| Event::new(K::AddMana, b).with_seat(0).with_c(mana::word(mana::key(0, 1, mana::GENERIC), 1)));
    w.with(|cx| turn::enter(cx, gx_core::control::step::id::MAIN1).unwrap());
    let mut rng = StoreRng;
    let mut env = Env::new(&mut rng, &w.book, &mut *w.x);
    let Outcome::Decision(dec) = step::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env).unwrap() else {
        panic!("expected decision");
    };

    w.add_poison(0, 3);
    w.add_poison(1, 2);
    w.add_poison(2, 2);
    assert!(!w.has_deathtouch(bf_slot) && !w.can_cast(&dec, hand_slot));

    w.add_poison(1, 1);
    assert!(w.has_deathtouch(bf_slot) && w.can_cast(&dec, hand_slot));

    w.emit(|b| Event::new(K::SeatLeaves, b).with_b(1u32 << 1));
    assert!(!w.has_deathtouch(bf_slot) && !w.can_cast(&dec, hand_slot));
}
