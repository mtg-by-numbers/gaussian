//! Target-word total constraints (`Program::target_totals`; CR 601.2c, 115.1,
//! 107.1b, 107.3m, 602.2b, 603.3d, 608.2b). Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, cast, step,
};
use gx_core::exec::zone_code as zc;
use gx_core::legal::{arg_of, class, class_of, code, operand::OBJECT_BASE};
use gx_prog::filter::Filter;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{
    Ability, On, Spell, Target, TargetTotal, Timing, TotalCap, TotalProp, Trigger, seat as tseat,
    this as tthis,
};
use gx_state::event::{EmitStore, Event, EventKind as K, mana, stack_word};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, features::Features};
use gx_view::sba_cand::counter::PLUS_ONE;

const R: u16 = 7;
const DECK: [u16; 20] = [1; 20];
const SRC: u16 = 2;
const OBJ: u16 = 10;

struct Book {
    ops: [Op; 4],
    n: usize,
    tgts: [Target; 4],
    n_tgt: usize,
    up_to: u16,
    totals: [TargetTotal; 1],
    kind: u8, // 0 spell, 1 spell-X, 2 graveyard ability, 3 ETB-X trigger
    objs: [(u16, u8, i16); 6],
}

#[rustfmt::skip]
impl Book {
    fn new(z: u8, ty: u16, n_tgt: usize, tot: TargetTotal, kind: u8, asm: &str, os: &[(u16, u8, i16)]) -> Self {
        let (mut ops, mut objs) = ([Op::ZERO; 4], [(CREATURE, 0, 1); 6]);
        let n = assemble(asm, &mut ops).unwrap() + 1;
        objs[..os.len()].copy_from_slice(os);
        let opt = (1u16 << n_tgt) - 1;
        Self { ops, n, tgts: [Target::plain(1 << z, ty, false); 4], n_tgt, up_to: opt | ((opt & !1) << 8), totals: [tot], kind, objs }
    }
    fn eff(&self) -> Spell<'_> {
        Spell { targets: &self.tgts[..self.n_tgt], ops: &self.ops[..self.n], regs: 4, routine: R, x: u8::from(self.kind == 1), ..Spell::EMPTY }
    }
}

#[rustfmt::skip]
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let z = Face::default();
        match c {
            SRC if self.kind <= 1 => Face { types: SORCERY, ..z },
            SRC => Face { types: CREATURE, power: 2, toughness: 2, ..z },
            c if c >= OBJ => self.objs.get(usize::from(c - OBJ)).map_or(z, |&(t, mv, p)| Face { types: t, mana_value: mv, power: p, toughness: 2, ..z }),
            _ => z,
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        if c == SRC && self.kind <= 1 { Some(self.eff()) }
        else if c == SRC && self.kind == 3 { Some(Spell { timing: Timing::Sorcery, x: 1, routine: R + 1, ..Spell::EMPTY }) }
        else { None }
    }
    fn features(&self) -> Features { Features { triggers: self.kind == 3, ..Features::NONE } }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> { (self.kind <= 1 && r == R).then(|| self.eff()) }
    fn has_hand_abilities(&self) -> bool { self.kind == 2 }
    fn has_graveyard_abilities(&self) -> bool { self.kind == 2 }
    fn hand_abilities(&self, c: u16, _: u8) -> u8 { u8::from(self.kind == 2 && c == SRC) }
    fn ability(&self, c: u16, _: u8, k: u8) -> Option<Ability<'_>> { (self.kind == 2 && c == SRC && k == 0).then(|| Ability { effect: self.eff(), zone: 2, ..Ability::default() }) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> { (self.kind == 2 && r == R).then(|| self.ability(SRC, 0, 0)).flatten() }
    fn trigger(&self, c: u16, _: u8, k: u8) -> Option<Trigger<'_>> { (self.kind == 3 && c == SRC && k == 0).then(|| Trigger { on: On::Enter, seat: tseat::ANY, this: tthis::SOURCE, filter: Filter::ANY, effect: self.eff() }) }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> { (self.kind == 3 && r == R).then(|| self.trigger(SRC, 0, 0)).flatten() }
    fn up_to_targets(&self, r: u16) -> u16 { if r == R { self.up_to } else { 0 } }
    fn has_target_totals(&self) -> bool { true }
    fn target_totals(&self, r: u16) -> &[TargetTotal] { if r == R { &self.totals } else { &[] } }
}

struct W { g: Box<n4::Store>, d: Box<n4::Derived>, x: Box<Scratch>, book: Book, next: u32 }

impl W {
    fn setup<const N: usize>(book: Book, oz: u8) -> (Self, Decision, ObjRef, [ObjRef; N]) {
        let in_gy = book.kind == 2;
        let mut w = Self { g: Box::new(n4::Store::EMPTY), d: Box::new(n4::Derived::ZERO), x: Box::new(Scratch::ZERO), book, next: 300 };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap());
        let Outcome::Decision(mut d) = step::<NoJournal, (), n4::Store, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut Env::new(&mut StoreRng, &w.book, &mut *w.x)).unwrap() else { panic!() };
        while !(d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 1) { d = w.apply(d, 0); }
        let s = d.seat;
        let cz = if in_gy { zone::graveyard(usize::from(s)) } else { zone::hand(usize::from(s)) };
        let z = if oz == zc::GRAVEYARD { zone::graveyard(usize::from(s)) } else { zone::battlefield(4) };
        let src = w.put(SRC, cz, s);
        let objs = std::array::from_fn(|i| w.put(OBJ + i as u16, z, s));
        while !(d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 3) { d = w.apply(d, 0); }
        (w, d, src, objs)
    }
    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> T) -> T {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut (), &mut env))
    }
    fn apply(&mut self, d: Decision, i: u16) -> Decision {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        let Outcome::Decision(n) = apply::<NoJournal, (), n4::Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap() else { panic!() };
        n
    }
    fn codes(&mut self, d: Decision) -> Vec<u32> {
        self.with(|cx| { let f = cx.frame(d.frame).unwrap(); (0..d.count).map(|i| gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()).collect() })
    }
    fn put(&mut self, card: u16, z: u8, owner: u8) -> ObjRef {
        let id = self.next;
        self.next += 1;
        let o = self.with(|cx| { let b = cx.batch().unwrap(); cx.emit_with(&Event::zone_move(b, id, pack_dest(z, Pos::Bottom), Cause::Create).with_b(u32::from(card) | u32::from(owner) << 24), &[]).unwrap() });
        self.g.slots[usize::from(o.slot)].set_controller(owner);
        o
    }
    fn emit(&mut self, f: impl FnOnce(u16) -> Event) { self.with(|cx| { let b = cx.batch().unwrap(); cx.emit_with(&f(b), &[]).unwrap(); }); }
    fn pick(&mut self, d: Decision, want: u32) -> Decision { let i = self.codes(d).iter().position(|&c| c == want).unwrap(); self.apply(d, i as u16) }
    fn cast(&mut self, p: Decision, s: ObjRef) -> Decision { self.pick(p, code(class::CAST, cast::operand(s.slot, 0, 0))) }
    fn choose(&mut self, d: Decision, o: ObjRef) -> Decision { self.pick(d, code(class::CHOOSE, OBJECT_BASE + u32::from(o.slot))) }
    fn targets(&mut self, d: Decision) -> (bool, Vec<u16>) {
        let cs = self.codes(d);
        (cs.iter().any(|&c| class_of(c) == class::DONE), cs.into_iter().filter(|&c| class_of(c) == class::CHOOSE).map(|c| (arg_of(c) - OBJECT_BASE) as u16).collect())
    }
    fn stack_targets(&mut self) -> [u32; 8] {
        let so = { let r = self.g.regions(); let si = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0]; ObjRef { slot: si, incarnation: r.slots[usize::from(si)].incarnation } };
        cast::targets_of(&mut *self.g, so, 4)
    }
}

fn tot(mask: u8, prop: TotalProp, cap: TotalCap) -> TargetTotal { TargetTotal { mask, prop, cap } }

#[test]
fn spell_fixed_mv_and_power_caps() {
    let os = [(CREATURE, 5, 1), (CREATURE, 4, 1), (CREATURE, 3, 1), (CREATURE, 2, 1), (CREATURE, 0, 1)];
    let (mut w, p, sp, [c5, c4, c3, c2, c0]) = W::setup(Book::new(zc::GRAVEYARD, CREATURE, 4, tot(0x0F, TotalProp::ManaValue, TotalCap::Fixed(8)), 0, "RET", &os), zc::GRAVEYARD);
    let d0 = w.cast(p, sp);
    assert_eq!(w.targets(d0), (true, vec![c5.slot, c4.slot, c3.slot, c2.slot, c0.slot]));
    let d1 = w.choose(d0, c5);
    assert_eq!(w.targets(d1), (true, vec![c3.slot, c2.slot, c0.slot]));
    let bad = code(class::CHOOSE, OBJECT_BASE + u32::from(c4.slot));
    assert!(matches!(w.with(|cx| { let f = cx.frame(d1.frame).unwrap(); cast::resume(cx, f, d1, bad) }), Err(StepError::OutOfRange)));
    let d2 = w.choose(d1, c3);
    assert_eq!(w.targets(d2), (true, vec![c0.slot]));
    assert_eq!(w.pick(d2, code(class::DONE, 0)).kind, DecisionKind::Priority);
    assert_eq!(&w.stack_targets()[..3], &[c5.to_u32(), c3.to_u32(), stack_word::UNCHOSEN]);

    let os = [(CREATURE, 1, -2), (CREATURE, 5, 6), (CREATURE, 4, 5)];
    let (mut w, p, sp, [n2, p6, p5]) = W::setup(Book::new(zc::BATTLEFIELD, CREATURE, 3, tot(0x07, TotalProp::Power, TotalCap::Fixed(4)), 0, "RET", &os), zc::BATTLEFIELD);
    let d0 = w.cast(p, sp);
    assert_eq!(w.targets(d0), (true, vec![n2.slot]));
    let d1 = w.choose(d0, n2);
    assert_eq!(w.targets(d1), (true, vec![p6.slot, p5.slot]));
    // CR 601.2c: with no candidate left the third target is not asked.
    assert_eq!(w.choose(d1, p6).kind, DecisionKind::Priority);
}

#[test]
fn spell_cast_x_and_graveyard_ability_caps() {
    let os = [(CREATURE, 2, 2), (CREATURE, 1, 2), (CREATURE, 4, 2)];
    let (mut w, p, sp, [m2, m1, _]) = W::setup(Book::new(zc::BATTLEFIELD, CREATURE, 3, tot(0x07, TotalProp::ManaValue, TotalCap::CastX), 1, "RET", &os), zc::BATTLEFIELD);
    w.emit(|b| Event::new(K::AddMana, b).with_seat(p.seat).with_c(mana::word(mana::key(0, 5, mana::GENERIC), 3)));
    let dx = w.cast(p, sp);
    let d0 = w.pick(dx, code(class::CHOOSE, 3));
    assert_eq!(w.targets(d0), (true, vec![m2.slot, m1.slot]));
    let d1 = w.choose(d0, m2);
    assert_eq!(w.targets(d1), (true, vec![m1.slot]));
    assert_eq!(w.choose(d1, m1).kind, DecisionKind::Priority);

    let os = [(CREATURE, 4, 1), (CREATURE, 3, 1), (CREATURE, 2, 1)];
    let (mut w, p, src, [c4, c3, c2]) = W::setup(Book::new(zc::GRAVEYARD, CREATURE, 3, tot(0x07, TotalProp::ManaValue, TotalCap::Fixed(6)), 2, "RET", &os), zc::GRAVEYARD);
    let act = w.codes(p).into_iter().find(|&c| class_of(c) == class::ACTIVATE).unwrap();
    let d0 = w.pick(p, act);
    assert_eq!(w.targets(d0), (true, vec![src.slot, c4.slot, c3.slot, c2.slot]));
    let d1 = w.choose(d0, c4);
    let (done, s1) = w.targets(d1);
    assert!(done && s1.contains(&c2.slot) && !s1.contains(&c3.slot));
}

#[test]
fn etb_trigger_cast_x_cap_reads_source_x_and_skips_when_full() {
    let os = [(ARTIFACT, 2, 0), (ARTIFACT, 1, 0), (ARTIFACT, 4, 0)];
    let (mut w, p, cr, [a2, a1, _]) = W::setup(Book::new(zc::BATTLEFIELD, ARTIFACT, 4, tot(0x0F, TotalProp::ManaValue, TotalCap::CastX), 3, "RET", &os), zc::BATTLEFIELD);
    w.emit(|b| Event::new(K::AddMana, b).with_seat(p.seat).with_c(mana::word(mana::key(0, 5, mana::GENERIC), 3)));
    let dx = w.cast(p, cr);
    let mut d = w.pick(dx, code(class::CHOOSE, 3));
    while d.kind != DecisionKind::Choose { d = w.apply(d, 0); }
    assert_eq!(w.targets(d), (true, vec![a2.slot, a1.slot]));
    let d1 = w.choose(d, a2);
    assert_eq!(w.targets(d1), (true, vec![a1.slot]));
    assert_eq!(w.choose(d1, a1).kind, DecisionKind::Priority);
    assert_eq!(&w.stack_targets()[..3], &[a2.to_u32(), a1.to_u32(), stack_word::UNCHOSEN]);
}

#[test]
fn resolution_recheck_and_over_cap_done_refusal() {
    let (mut w, p, sp, [c0, c1]) = W::setup(Book::new(zc::BATTLEFIELD, CREATURE, 2, tot(0x03, TotalProp::Power, TotalCap::Fixed(5)), 0, "DESTROY r0\nDESTROY r1\nRET", &[(CREATURE, 2, 2), (CREATURE, 2, 2)]), zc::BATTLEFIELD);
    let d0 = w.cast(p, sp);
    let d1 = w.choose(d0, c0);
    let mut pr = w.choose(d1, c1);
    w.emit(|b| Event::new(K::AddCounters, b).with_a(c0.to_u32()).with_c(u32::from(PLUS_ONE) | 2 << 8));
    for _ in 0..4 { pr = w.apply(pr, 0); }
    let bf = zone::battlefield(4);
    assert_eq!((w.g.slots[usize::from(c0.slot)].zone, w.g.slots[usize::from(c1.slot)].zone), (bf, bf));

    let (mut w, p, sp, [c0]) = W::setup(Book::new(zc::BATTLEFIELD, CREATURE, 2, tot(0x03, TotalProp::Power, TotalCap::Fixed(3)), 0, "RET", &[(CREATURE, 2, 3)]), zc::BATTLEFIELD);
    let d0 = w.cast(p, sp);
    let d1 = w.choose(d0, c0);
    w.emit(|b| Event::new(K::AddCounters, b).with_a(c0.to_u32()).with_c(u32::from(PLUS_ONE) | 1 << 8));
    let mut buf = [0u32; 8];
    let n = w.with(|cx| { let mut sink = gx_core::legal::Sink::all(&mut buf); let f = cx.frame(d1.frame).unwrap(); cast::enumerate(cx, f, DecisionKind::Choose, &mut sink).unwrap(); sink.count() as usize });
    assert!(!buf[..n].contains(&code(class::DONE, 0)));
    assert!(matches!(w.with(|cx| { let f = cx.frame(d1.frame).unwrap(); cast::resume(cx, f, d1, code(class::DONE, 0)) }), Err(StepError::OutOfRange)));
}
