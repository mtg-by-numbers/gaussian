//! CR 702.179a-f: Start your engines! SBA, inherent once-per-turn speed-up
//! trigger, and MaxSpeed condition evaluation.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, step, turn};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::legal::{self, Sink, class, class_of, code};
use gx_core::trigger::inherent;
use gx_prog::filter::{Filter, prop};
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Cond, Leg, On, Spell, Trigger, cond, leg, seat as tseat, this};
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static, static_cond};
use gx_view::derive::PullCx;

const SYE: [Static; 1] = [Static { routine: 1, parts: 0, zones: 0 }];
const M_LEG: [Leg; 1] = [Leg { kind: leg::REQUIRES_CONTROL, n: leg::MAX_SPEED, filter: Filter::ANY }];
const CTL: u16 = OpCtx::Controller as u16;
const M_CI: u8 = (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2);
const M_RCI: u8 = (Mode::Reg as u8) | ((Mode::Ctx as u8) << 2) | ((Mode::Imm as u8) << 4);
const RET: Op = Op::new(Opcode::Ret, 0, 0, 0, 0);
const GAIN1: [Op; 2] = [Op::new(Opcode::GainLife, M_CI, CTL, 1, 0), RET];
const GET_SPD: [Op; 2] = [Op::new(Opcode::Get, M_RCI, 0, CTL, prop::SPEED as u16), RET];
const GET_MAX: [Op; 2] = [Op::new(Opcode::Get, M_RCI, 0, CTL, prop::MAX_SPEED as u16), RET];

struct Book;
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let pt = if c == 1 { 0 } else { 2 };
        Face { types: CREATURE, power: pt, toughness: pt, name: u32::from(c), ..Face::default() }
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] { if c == 1 { &SYE } else { &[] } }
    fn has_static_conds(&self) -> bool { true }
    fn static_cond(&self, c: u16, _: u8, i: u8) -> u8 {
        if c == 1 && i == 0 { static_cond::START_YOUR_ENGINES } else { static_cond::NONE }
    }
    fn has_hand_abilities(&self) -> bool { true }
    fn has_graveyard_abilities(&self) -> bool { true }
    fn hand_abilities(&self, c: u16, _: u8) -> u8 { if c == 2 { 1 << 1 } else { 0 } }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let effect = Spell { ops: &GAIN1, routine: 10 + u16::from(i), ..Spell::EMPTY };
        (c == 2 && i <= 1).then_some(Ability { costs: &M_LEG, zone: if i == 1 { 2 } else { 0 }, effect, ..Ability::default() })
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        let effect = Spell { ops: &GAIN1, routine: 20, ..Spell::EMPTY };
        (c == 2 && i == 0).then_some(Trigger { on: On::GainLife, seat: tseat::YOU, this: this::ANY, filter: Filter::ANY, effect })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> { (r == 20).then(|| self.trigger(2, 0, 0).unwrap()) }
    fn trigger_cond(&self, r: u16) -> Cond {
        if r == 20 { Cond { kind: cond::MAX_SPEED, ..Cond::NONE } } else { Cond::NONE }
    }
}

struct W { g: Box<St>, d: Box<Dv>, x: Box<Scratch>, next: u32 }
impl W {
    fn new(seats: u8) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        g.header.seat_fields[0] = seats;
        for s in 0..usize::from(seats) { g.seats[s].life = 20; }
        Self { g, d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), next: 0 }
    }
    fn em(&mut self, ev: Event) { emit::<Full, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap(); }
    fn put(&mut self, card: u16, z: u8) {
        let s = self.next; self.next += 1;
        self.em(Event::zone_move(0, s, pack_dest(z, Pos::Top), Cause::Create).with_b(u32::from(card)));
    }
    fn spd(&mut self, seat: u8, v: u8) {
        self.em(Event::new(K::Designate, 0).with_seat(seat).with_c(u32::from(designation::SPEED) | (u32::from(v) << 8)));
    }
    fn act(&mut self, rows: &[Event]) {
        let mut p = PullCx::new(&Book, &mut *self.x);
        act::act::<Full, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut p, rows, &[], &[]).unwrap();
    }
    fn main(&mut self) -> Decision {
        let (mut rng, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut rng, &Book, &mut *self.x);
        turn::enter(&mut Ctx::<Full, (), _, _>::new(&mut *self.g, &mut *self.d, &mut log, &mut env), gx_core::control::step::id::MAIN1).unwrap();
        let Outcome::Decision(d) = step::<Full, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env).unwrap() else { panic!() };
        d
    }
    fn pass(&mut self, mut d: Decision, n: usize) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &Book, &mut *self.x);
        for _ in 0..n {
            let Outcome::Decision(nx) = apply::<Full, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut env, d.tag, 0).unwrap() else { panic!() };
            d = nx;
        }
    }
    fn pend(&self) -> Vec<(u8, u16, u32)> {
        self.g.pending.iter().enumerate()
            .filter(|&(i, _)| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|(_, p)| (p.controller, p.ability, p.source)).collect()
    }
    fn acts(&mut self, d: Decision) -> Vec<u32> {
        let (mut rng, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut rng, &Book, &mut *self.x);
        let mut cx = Ctx::<Full, (), _, _>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        let mut buf = [0u32; 32];
        let mut s = Sink::all(&mut buf);
        legal::enumerate(&mut cx, f, d.kind, &mut s);
        let n = s.count() as usize;
        buf[..n].iter().copied().filter(|&c| class_of(c) == class::ACTIVATE).collect()
    }
}

#[test]
fn start_engines_sba_sets_speed_to_one_simultaneously() {
    let mut w = W::new(2);
    w.put(1, zone::battlefield(N));
    w.put(1, zone::battlefield(N));
    let _ = w.main();
    assert_eq!((w.g.seats[0].speed, w.g.seats[1].speed), (1, 0), "CR 702.179a");
    assert_eq!(w.g.slots[0].zone, zone::graveyard(0), "CR 704.3 simultaneous 0/0 SBA");
}

#[test]
fn speed_up_triggers_on_opponent_life_loss_during_your_turn() {
    let mut w = W::new(3);
    w.act(&[Event::lose_life(0, 1, 2, 0)]);
    assert!(w.pend().is_empty(), "speed 0 does not trigger");
    w.spd(0, 1);
    w.act(&[Event::lose_life(0, 1, 2, 0), Event::lose_life(0, 2, 1, 0)]);
    assert_eq!(w.pend(), vec![(0, inherent::SPEED_UP, 0)]);
    w.act(&[Event::lose_life(0, 1, 1, 0)]);
    assert_eq!(w.pend().len(), 1, "CR 702.179d once per turn");
    let d = w.main();
    w.pass(d, 3);
    assert_eq!(w.g.seats[0].speed, 2, "CR 702.179d: 1 -> 2");
    w.em(Event::new(K::TurnBegin, 0).with_seat(1));
    w.act(&[Event::lose_life(0, 2, 1, 0)]);
    assert!(w.pend().is_empty(), "not active turn");
    w.em(Event::new(K::TurnBegin, 0).with_seat(0));
    w.act(&[Event::lose_life(0, 0, 1, 0)]);
    assert!(w.pend().is_empty(), "own loss ignored");
    w.act(&[Event::lose_life(0, 1, 1, 0)]);
    assert_eq!(w.pend(), vec![(0, inherent::SPEED_UP, 0)]);

    let mut w2 = W::new(2);
    w2.spd(0, 3);
    w2.act(&[Event::lose_life(0, 1, 1, 0)]);
    let d2 = w2.main();
    w2.spd(0, 4);
    w2.pass(d2, 2);
    assert_eq!(w2.g.seats[0].speed, 4, "CR 603.4 intervening-if & cap 4");
    w2.em(Event::new(K::TurnBegin, 0).with_seat(0));
    w2.act(&[Event::lose_life(0, 1, 1, 0)]);
    assert!(w2.pend().is_empty(), "speed 4 does not trigger");
}

#[test]
fn max_speed_activation_trigger_cond_and_get() {
    let mut w = W::new(2);
    w.put(2, zone::battlefield(N));
    w.put(2, zone::graveyard(0));
    let d = w.main();
    w.spd(0, 3);
    assert!(w.acts(d).is_empty());
    w.act(&[Event::gain_life(0, 0, 1, 0)]);
    assert!(w.pend().is_empty());
    w.spd(0, 4);
    assert_eq!(w.acts(d), vec![code(class::ACTIVATE, 0), code(class::ACTIVATE, (1 << 8) | 1)]);
    w.act(&[Event::gain_life(0, 0, 1, 0)]);
    assert_eq!(w.pend().len(), 1);

    let get = |spd: u8, ops: &'static [Op]| -> u32 {
        let mut w = W::new(2);
        if spd > 0 { w.spd(0, spd); }
        let (mut st, mut pl) = ([Event::ZERO; 16], [0u16; 32]);
        let wk = Work { staged: &mut st, payload: &mut pl, derive: PullCx::new(&Book, &mut *w.x) };
        let mut ex = Exec::new(Context::seats(0, 0), wk);
        ex.run::<Full, (), St, StoreRng>(&mut *w.g, &mut *w.d, &mut (), &mut StoreRng, &Routine { ops, consts: &[] }, 64).unwrap();
        ex.regs.r[0]
    };
    assert_eq!((get(0, &GET_SPD), get(3, &GET_SPD), get(3, &GET_MAX), get(4, &GET_MAX)), (0, 3, 0, 1));
}
