//! Runtime execution of `Effect::PutOntoBattlefieldWithCounters` and entering
//! `ADD_COUNTERS` (`ENTERING_COUNTER`, CR 110.2a, 122.1, 122.1b, 122.6,
//! 122.6a, 400.6, 608.2c, 614.1c, 614.1d). Invented IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes as CompileSubtypes;
use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_compile::routine::counter as ids;
use gx_compile::routine::{Compiled, assemble_text, compile};
use gx_core::control::StoreRng;
use gx_core::exec::{Context, EACH_KIND_COUNTER, ENTERING_COUNTER, Exec, ExecError, Routine, Work};
use gx_ir::effect::{Body, Counter, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef as IrObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::enter::Grant;
use gx_prog::filter::Subtypes;
use gx_prog::op::{Ctx, Opcode, d02_ir_program_filters::signature_keywords as kw};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;
const ZERO: u16 = 601;
const RELIC: u16 = 602;
const GRANT: u16 = 603;
const GRANT_ONE: [Grant; 1] = [Grant { types_any: CREATURE, subtype: 0, counter: counter::PLUS_ONE, n: 1, per_types: 0, per_subtype: 0, flags: 0, ..Grant::NONE }];

struct Book;
impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face { types: if card == RELIC { ARTIFACT } else { CREATURE }, name: u32::from(card), ..Face::default() }
    }
    fn subtypes(&self, _: u16, _: u8) -> Subtypes { [0; gx_prog::filter::SUBTYPE_CELLS] }
    fn has_entry_grants(&self) -> bool { true }
    fn entry_grants(&self, card: u16, _: u8) -> &[Grant] { if card == GRANT { &GRANT_ONE } else { &[] } }
}

#[derive(Default)]
struct CaptureLog(Vec<Event>);
impl FullLog for CaptureLog {
    fn append(&mut self, ev: &Event) { self.0.push(*ev); }
    fn mark(&self) -> FullMark { FullMark { ring_tail: self.0.len() as u64, chain_hash: 0 } }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> { Ok(()) }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> { self.0.truncate(m.ring_tail as usize); Ok(()) }
}

struct World { g: Box<St>, d: Box<Dv>, x: Box<Scratch>, book: Book }
impl World {
    fn new() -> Self { Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), book: Book } }
    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let s = (0..self.g.regions().slots.len()).find(|&i| zone::bit(self.g.regions().free, i)).unwrap();
        let ev = Event::zone_move(0, s as u32 | u32::from(card) << 16, pack_dest(z, Pos::Top), Cause::Create).with_b(u32::from(card) | u32::from(seat) << 24);
        gx_state::event::emit::<Undo, _, _>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap()
    }
    fn run(&mut self, c: &Compiled, ctx: Context, r0: Option<ObjRef>) -> CaptureLog {
        let (mut st, mut pay, mut rng, mut log) = ([Event::ZERO; 64], [0u16; 64], StoreRng, CaptureLog::default());
        let mut ex = Exec::new(ctx, Work { staged: &mut st, payload: &mut pay, derive: PullCx::new(&self.book, &mut *self.x) });
        if let Some(o) = r0 { ex.regs.r[0] = o.to_u32(); }
        ex.run::<Full, _, St, StoreRng>(&mut self.g, &mut self.d, &mut log, &mut rng, &Routine { ops: &c.ops, consts: &c.words }, 1024).unwrap();
        log
    }
    fn cnt(&self, slot: u16, id: u8) -> u32 { counters_in(self.g.facts().counter_spill, &self.g.facts().slots[usize::from(slot)], id) }
}

fn gy_t() -> Target { Target { kind: TargetKind::Object(Zone::Graveyard), filter: Filter::Type(CardType::Creature), players: Players::All } }
fn comp(targets: Vec<Target>, set: ObjSet, controller: PlayerRef, tapped: bool, counter: Counter, count: Value) -> Compiled {
    compile(&Body { targets, effects: vec![Effect::PutOntoBattlefieldWithCounters { set, controller, tapped, counter, count }], ..Body::default() }, &CompileSubtypes::default()).unwrap()
}

/// CR 122.6, 614.1c, 614.1d: 0/0 target enters tapped with two +1/+1 counters in one batch.
#[test]
fn put_onto_battlefield_with_entering_counters_in_one_batch() {
    let mut w = World::new();
    let card = w.put(0, zone::graveyard(0), ZERO);
    let c = comp(vec![gy_t()], ObjSet::One(IrObjRef::Target(0)), PlayerRef::You, true, Counter::PlusOne, Value::Fixed(2));
    let log = w.run(&c, Context::seats(0, 0), Some(card));
    let sl = w.g.facts().slots[usize::from(card.slot)];
    assert_eq!((sl.zone, sl.status & status::TAPPED != 0, w.cnt(card.slot, counter::PLUS_ONE)), (zone::battlefield(4), true, 2));
    let zm = log.0.iter().find(|e| e.event_kind() == Some(K::ZoneMove)).unwrap();
    let ac = log.0.iter().find(|e| e.event_kind() == Some(K::AddCounters)).unwrap();
    assert_eq!((zm.batch, ac.seat()), (ac.batch, 0));
    PullCx::new(&w.book, &mut *w.x).pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
    assert_eq!((chars::power(&w.d.view(), usize::from(card.slot)), chars::toughness(&w.d.view(), usize::from(card.slot))), (Some(2), Some(2)));
}

/// CR 110.2a, 122.1b, 122.6a, 614.12: controller override + keyword counter + grant; Source + X.
#[test]
fn controller_override_keyword_named_x_and_source() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    w.put(0, bf, GRANT);
    let opp = w.put(1, zone::graveyard(1), ZERO);
    let fi = gx_ir::effect::KEYWORD_COUNTERS.iter().position(|&k| k == "Flying").unwrap() as u8;
    let fid = ids::of(Counter::Keyword(fi), &CompileSubtypes::default()).unwrap();
    let c = comp(vec![gy_t()], ObjSet::One(IrObjRef::Target(0)), PlayerRef::You, false, Counter::Keyword(fi), Value::Fixed(1));
    let log = w.run(&c, Context::seats(0, 0), Some(opp));
    let sl = w.g.facts().slots[usize::from(opp.slot)];
    assert_eq!((sl.zone, sl.controller(), sl.owner(), sl.status & status::TAPPED), (bf, 0, 1, 0));
    assert_eq!((w.cnt(opp.slot, fid), w.cnt(opp.slot, counter::PLUS_ONE)), (1, 1));
    assert_eq!(log.0.iter().find(|e| e.event_kind() == Some(K::AddCounters) && (e.c() & 0xff) as u8 == fid).unwrap().seat(), 0);
    PullCx::new(&w.book, &mut *w.x).pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
    assert_ne!(chars::keywords(&chars::get(&w.d.view(), usize::from(opp.slot)).unwrap()) & kw::FLYING, 0);

    let sc = comp(vec![], ObjSet::One(IrObjRef::Source), PlayerRef::You, true, Counter::Charge, Value::X);
    for (xv, want) in [(3, 3), (0, 0)] {
        let s = w.put(0, zone::graveyard(0), RELIC);
        let mut ctx = Context::seats(0, 0);
        (ctx.slots[Ctx::Source as usize], ctx.slots[Ctx::X as usize]) = (s.to_u32(), xv);
        w.run(&sc, ctx, None);
        let sl = w.g.facts().slots[usize::from(s.slot)];
        assert_eq!((sl.zone, sl.status & status::TAPPED != 0, w.cnt(s.slot, ids::CHARGE)), (bf, true, want));
    }
}

/// CR 400.6, 122.6: graveyard zone set enters simultaneously in one batch.
#[test]
fn zone_set_enters_together_with_counters() {
    let mut w = World::new();
    let (gy0, bf) = (zone::graveyard(0), zone::battlefield(4));
    let (c1, c2, relic) = (w.put(0, gy0, ZERO), w.put(0, gy0, ZERO), w.put(0, gy0, RELIC));
    let set = ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(PlayerRef::You)), filter: Filter::Type(CardType::Creature) };
    let log = w.run(&comp(vec![], set, PlayerRef::You, false, Counter::PlusOne, Value::Fixed(3)), Context::seats(0, 0), None);
    let f = w.g.facts();
    assert_eq!((f.slots[usize::from(c1.slot)].zone, f.slots[usize::from(c2.slot)].zone, f.slots[usize::from(relic.slot)].zone), (bf, bf, gy0));
    assert_eq!((w.cnt(c1.slot, counter::PLUS_ONE), w.cnt(c2.slot, counter::PLUS_ONE), w.cnt(relic.slot, counter::PLUS_ONE)), (3, 3, 0));
    let bs: Vec<u16> = log.0.iter().filter(|e| matches!(e.event_kind(), Some(K::ZoneMove | K::AddCounters))).map(|e| e.batch).collect();
    assert_eq!(bs.len(), 4);
    assert!(bs.iter().all(|&b| b == bs[0]));
}

/// Already-on-battlefield object gets no counters; invalid operands error.
#[test]
fn already_on_battlefield_gets_no_counters_and_bad_operands_error() {
    let mut w = World::new();
    let bf_card = w.put(0, zone::battlefield(4), ZERO);
    let bf_t = Target { kind: TargetKind::Object(Zone::Battlefield), filter: Filter::Type(CardType::Creature), players: Players::All };
    w.run(&comp(vec![bf_t], ObjSet::One(IrObjRef::Target(0)), PlayerRef::You, true, Counter::PlusOne, Value::Fixed(2)), Context::seats(0, 0), Some(bf_card));
    assert_eq!((w.cnt(bf_card.slot, counter::PLUS_ONE), w.g.facts().slots[usize::from(bf_card.slot)].status & status::TAPPED), (0, 0));

    let ep = u16::from(counter::PLUS_ONE) | ENTERING_COUNTER;
    for (text, op) in [(format!("ADD_COUNTERS ctx.controller, #{ep}, #1\nRET"), Opcode::AddCounters), (format!("REMOVE_COUNTERS r0, #{ep}, #1\nRET"), Opcode::RemoveCounters)] {
        let ops = assemble_text(&text).unwrap();
        let (mut st, mut pay, mut rng) = ([Event::ZERO; 16], [0u16; 16], StoreRng);
        let mut ex = Exec::new(Context::seats(0, 0), Work { staged: &mut st, payload: &mut pay, derive: PullCx::new(&w.book, &mut *w.x) });
        ex.regs.r[0] = bf_card.to_u32();
        assert_eq!(ex.run::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut rng, &Routine { ops: &ops, consts: &[] }, 64).unwrap_err(), ExecError::Operand { pc: 0, op });
    }
}

/// CR 701.10e, 122.1, 608.2f: `ADD_COUNTERS` with `EACH_KIND_COUNTER` gives each kind
/// the object, or the player, holds its own number times the count, none to a kind it lacks.
#[test]
fn every_kind_is_doubled_by_its_own_number() {
    let mut w = World::new();
    let o = w.put(0, zone::battlefield(4), ZERO);
    let run = |w: &mut World, text: String| {
        let ops = assemble_text(&text).unwrap();
        let (mut st, mut pay, mut rng) = ([Event::ZERO; 16], [0u16; 16], StoreRng);
        let mut ex = Exec::new(Context::seats(0, 0), Work { staged: &mut st, payload: &mut pay, derive: PullCx::new(&w.book, &mut *w.x) });
        ex.regs.r[0] = o.to_u32();
        ex.run::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut rng, &Routine { ops: &ops, consts: &[] }, 64)
    };
    let (a, b) = (ids::PLUS_ONE, ids::CHARGE);
    run(&mut w, format!("ADD_COUNTERS r0, #{a}, #3\nADD_COUNTERS r0, #{b}, #2\nRET")).unwrap();
    assert_eq!((w.cnt(o.slot, a), w.cnt(o.slot, b), w.cnt(o.slot, ids::LORE)), (3, 2, 0));
    run(&mut w, format!("ADD_COUNTERS r0, #{EACH_KIND_COUNTER}, #1\nRET")).unwrap();
    assert_eq!((w.cnt(o.slot, a), w.cnt(o.slot, b), w.cnt(o.slot, ids::LORE)), (6, 4, 0));
    run(&mut w, format!("ADD_COUNTERS r0, #{EACH_KIND_COUNTER}, #2\nRET")).unwrap();
    assert_eq!((w.cnt(o.slot, a), w.cnt(o.slot, b)), (18, 12));
    // A player who has none gets none.
    let was = *w.g;
    run(&mut w, format!("ADD_COUNTERS ctx.controller, #{EACH_KIND_COUNTER}, #1\nRET")).unwrap();
    assert!(*w.g == was, "nothing to double");
}

/// CR 122.1: `REMOVE_COUNTERS` with `EACH_KIND_COUNTER` takes every counter of
/// every kind the object, or the player, holds off, none from a kind it lacks; without the flag
/// id 0 is still an operand error.
#[test]
fn every_kind_is_removed_by_its_own_number() {
    let mut w = World::new();
    let o = w.put(0, zone::battlefield(4), ZERO);
    let run = |w: &mut World, text: String| {
        let ops = assemble_text(&text).unwrap();
        let (mut st, mut pay, mut rng) = ([Event::ZERO; 16], [0u16; 16], StoreRng);
        let mut ex = Exec::new(Context::seats(0, 0), Work { staged: &mut st, payload: &mut pay, derive: PullCx::new(&w.book, &mut *w.x) });
        ex.regs.r[0] = o.to_u32();
        ex.run::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut rng, &Routine { ops: &ops, consts: &[] }, 64)
    };
    let (a, b) = (ids::PLUS_ONE, ids::CHARGE);
    run(&mut w, format!("ADD_COUNTERS r0, #{a}, #3\nADD_COUNTERS r0, #{b}, #2\nRET")).unwrap();
    run(&mut w, format!("REMOVE_COUNTERS r0, #{EACH_KIND_COUNTER}, #1\nRET")).unwrap();
    assert_eq!((w.cnt(o.slot, a), w.cnt(o.slot, b), w.cnt(o.slot, ids::LORE)), (0, 0, 0));
    // Nothing held: nothing staged, no error.
    run(&mut w, format!("REMOVE_COUNTERS r0, #{EACH_KIND_COUNTER}, #1\nRET")).unwrap();
    let e = run(&mut w, "REMOVE_COUNTERS r0, #0, #1\nRET".into()).unwrap_err();
    assert_eq!(e, ExecError::Operand { pc: 0, op: Opcode::RemoveCounters });
    // A player loses what they have, and here has none (CR 609.3).
    let was = *w.g;
    run(&mut w, format!("REMOVE_COUNTERS ctx.controller, #{EACH_KIND_COUNTER}, #1\nRET")).unwrap();
    assert!(*w.g == was, "nothing to lose");
}
