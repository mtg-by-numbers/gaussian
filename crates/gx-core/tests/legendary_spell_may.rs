//! Resolution `CAST` with `MAY` does not pose its yes/no `Choose` decision for
//! a legendary instant or sorcery when the controller controls no phased-in
//! legendary creature or legendary planeswalker (CR 205.4e, 608.2g, 702.26b).
//!
//! Invented cards:
//! - "Stub Oath": legendary sorcery costing `{0}`.
//! - "Stub Spark": non-legendary instant costing `{0}`.
//! - "Stub King": legendary 2/2 creature.
//! - "Stub Seer": legendary planeswalker.
//! - "Stub Mirror": transforming card whose back face is a legendary instant.
//! - "Stub Surge": `{0}` instant whose routine runs `CAST` with `FREE | MAY`
//!   over `k0` (and optional `k1`).
//! - "Stub Shift": `{0}` instant whose routine runs `CAST` with
//!   `FREE | MAY | TRANSFORMED` over `k0`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, PLANESWALKER, SORCERY};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, layout};
use gx_view::sba_cand::ty::LEGENDARY;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const OATH: u16 = 2;
const SPARK: u16 = 3;
const KING: u16 = 4;
const SEER: u16 = 5;
const MIRROR: u16 = 6;
const SURGE: u16 = 7;
const SURGE_TWO: u16 = 8;
const SHIFT: u16 = 9;

struct Book {
    ret: [Op; 2],
    cast_may: [Op; 8],
    cast_may_len: usize,
    cast_may_two: [Op; 10],
    cast_may_two_len: usize,
    cast_xform_may: [Op; 8],
    cast_xform_may_len: usize,
    consts: [u32; 4],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut cast_may = [Op::ZERO; 8];
        let cast_may_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #3, #65535\nLOSE_LIFE ctx.controller, #1\nRET",
            &mut cast_may,
        )
        .unwrap()
            + 1;
        let mut cast_may_two = [Op::ZERO; 10];
        let cast_may_two_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nLOAD r2, k1\nSET_ADD s0, r2, #0\nCAST s0, #3, #65535\nLOSE_LIFE ctx.controller, #1\nRET",
            &mut cast_may_two,
        )
        .unwrap()
            + 1;
        let mut cast_xform_may = [Op::ZERO; 8];
        let cast_xform_may_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #35, #65535\nLOSE_LIFE ctx.controller, #1\nRET",
            &mut cast_xform_may,
        )
        .unwrap()
            + 1;
        Self {
            ret,
            cast_may,
            cast_may_len,
            cast_may_two,
            cast_may_two_len,
            cast_xform_may,
            cast_xform_may_len,
            consts: [0; 4],
        }
    }

    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        match (card, face) {
            (OATH, 0) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Sorcery,
                ops: &self.ret,
                regs: 1,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (SPARK, 0) | (MIRROR, 1) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.ret,
                regs: 1,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (SURGE, 0) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.cast_may[..self.cast_may_len],
                consts: &self.consts,
                regs: 0x18,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (SURGE_TWO, 0) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.cast_may_two[..self.cast_may_two_len],
                consts: &self.consts,
                regs: 0x18,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (SHIFT, 0) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.cast_xform_may[..self.cast_xform_may_len],
                consts: &self.consts,
                regs: 0x18,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn layout(&self, card: u16) -> u8 {
        if card == MIRROR {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }
    fn face(&self, card: u16, face: u8) -> Face {
        let (types, supertypes) = match (card, face) {
            (OATH, 0) => (SORCERY, LEGENDARY),
            (SPARK | SURGE | SURGE_TWO | SHIFT, 0) => (INSTANT, 0),
            (MIRROR, 0) => (CREATURE, 0),
            (MIRROR, 1) => (INSTANT, LEGENDARY),
            (KING, 0) => (CREATURE, LEGENDARY),
            (SEER, 0) => (PLANESWALKER, LEGENDARY),
            _ => (0, 0),
        };
        Face {
            name: u32::from(card) + 1,
            types,
            supertypes,
            power: if types & CREATURE != 0 { 2 } else { 0 },
            toughness: if types & CREATURE != 0 { 2 } else { 0 },
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_of(card, face)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        let card = r.checked_sub(100)?;
        let face = u8::from(card == MIRROR);
        self.spell_of(card, face)
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(2054));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }

    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn until_step(&mut self, start: Option<Decision>, want: u8) -> Decision {
        let mut o = match start {
            Some(d) => self.apply(&d, 0),
            None => self.step(),
        };
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == want {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("step {want} priority not reached");
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn stack_len(&self) -> usize {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        )
        .len()
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let mut buf = [0u32; 64];
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut buf);
            let f = cx.frame(d.frame).expect("posing frame");
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            (sink.count() as usize).min(buf.len())
        });
        let idx = buf[..n]
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {:?}", &buf[..n]));
        decision(self.apply(d, idx as u16))
    }

    fn pass_round(&mut self, d: Decision) -> Decision {
        let mut cur = d;
        for _ in 0..4 {
            cur = decision(self.apply(&cur, 0));
        }
        cur
    }
}

/// CR 205.4e + 608.2g + 702.26b: `CAST` with `MAY` asks no question for a
/// legendary sorcery (or transformed legendary back-face instant) when no
/// phased-in legend is controlled, and poses the choice once a legend enters.
#[test]
fn may_cast_of_legendary_spell_poses_no_choice_without_legend() {
    let mut w = World::new();
    let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
    let s = upkeep.seat;
    let hand = zone::hand(usize::from(s));
    let exile = zone::exile(4);
    let bf = zone::battlefield(4);

    let oath = w.put(400, OATH, s, exile);
    let mirror = w.put(401, MIRROR, s, exile);
    let surge1 = w.put(402, SURGE, s, hand);
    let surge2 = w.put(403, SURGE, s, hand);
    let surge3 = w.put(404, SURGE, s, hand);
    let surge4 = w.put(405, SURGE, s, hand);
    let shift1 = w.put(406, SHIFT, s, hand);
    let d = w.until_step(Some(upkeep), gx_core::control::step::id::MAIN1);

    // No legend controlled: no Choose decision is posed for @oath.
    w.book.consts = [oath.to_u32(), 0, 0, 0];
    let life = w.life(usize::from(s));
    let p = w.pick(&d, code(class::CAST, cast::operand(surge1.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        q.kind,
        DecisionKind::Priority,
        "CR 205.4e + 608.2g: must not pose a may-choice for a legendary spell without a legend"
    );
    assert_eq!(w.g.slots[oath.slot as usize].zone, exile);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.life(usize::from(s)), life - 1);

    // Transformed cast onto a legendary back-face instant without a legend: no Choose.
    w.book.consts = [mirror.to_u32(), 0, 0, 0];
    let life = w.life(usize::from(s));
    let p = w.pick(&q, code(class::CAST, cast::operand(shift1.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[mirror.slot as usize].zone, exile);
    assert_eq!(w.life(usize::from(s)), life - 1);

    // A phased-out legendary planeswalker still poses no Choose (CR 702.26b).
    let seer = w.put(410, SEER, s, bf);
    w.em(|b| Event::new(K::PhaseOut, b).with_a(seer.to_u32()));
    w.book.consts = [oath.to_u32(), 0, 0, 0];
    let p = w.pick(&q, code(class::CAST, cast::operand(surge2.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[oath.slot as usize].zone, exile);

    // With a phased-in legendary creature, the Choose IS posed: declining leaves @oath in exile.
    w.put(411, KING, s, bf);
    w.book.consts = [oath.to_u32(), 0, 0, 0];
    let p = w.pick(&q, code(class::CAST, cast::operand(surge3.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let ch = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(ch.kind, DecisionKind::Choose);
    let q = w.pick(&ch, code(class::CHOOSE, 0));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[oath.slot as usize].zone, exile);

    // Accepting casts @oath onto the stack.
    let p = w.pick(&q, code(class::CAST, cast::operand(surge4.slot, 0, 0)));
    let ch = w.pass_round(p);
    assert_eq!(ch.kind, DecisionKind::Choose);
    let q = w.pick(&ch, code(class::CHOOSE, 1));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[oath.slot as usize].zone, zone::stack(4));
    assert_eq!(w.stack_len(), 1);
}

/// Non-legendary candidate is still posed the may-choice with no legend held.
#[test]
fn may_cast_of_ordinary_spell_still_poses_choice_without_legend() {
    let mut w = World::new();
    let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
    let s = upkeep.seat;
    let hand = zone::hand(usize::from(s));
    let exile = zone::exile(4);

    let spark = w.put(400, SPARK, s, exile);
    let surge = w.put(401, SURGE, s, hand);
    let d = w.until_step(Some(upkeep), gx_core::control::step::id::MAIN1);

    w.book.consts = [spark.to_u32(), 0, 0, 0];
    let p = w.pick(&d, code(class::CAST, cast::operand(surge.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let ch = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(ch.kind, DecisionKind::Choose);
    let q = w.pick(&ch, code(class::CHOOSE, 1));
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[spark.slot as usize].zone, zone::stack(4));
    assert_eq!(w.stack_len(), 1);
}

/// A set holding one legendary sorcery (lower slot) and one ordinary instant
/// (higher slot), with no legend controlled, poses the may-choice once — for
/// the ordinary instant — leaving the legendary sorcery untouched in exile.
#[test]
fn may_cast_with_mixed_candidates_asks_once_for_ordinary_spell() {
    let mut w = World::new();
    let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
    let s = upkeep.seat;
    let hand = zone::hand(usize::from(s));
    let exile = zone::exile(4);

    let oath = w.put(400, OATH, s, exile);
    let spark = w.put(401, SPARK, s, exile);
    let surge_two = w.put(402, SURGE_TWO, s, hand);
    let d = w.until_step(Some(upkeep), gx_core::control::step::id::MAIN1);

    w.book.consts = [oath.to_u32(), spark.to_u32(), 0, 0];
    let life = w.life(usize::from(s));
    let p = w.pick(&d, code(class::CAST, cast::operand(surge_two.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let ch = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        ch.kind,
        DecisionKind::Choose,
        "must pose one may-choice for the ordinary candidate"
    );
    let armed = gx_alloc::check::arm();
    let after = w.pick(&ch, code(class::CHOOSE, 1));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        after.kind,
        DecisionKind::Priority,
        "must not pose a second choice; CAST finishes after casting the ordinary spell"
    );
    assert_eq!(w.g.slots[spark.slot as usize].zone, zone::stack(4));
    assert_eq!(w.g.slots[oath.slot as usize].zone, exile);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(w.life(usize::from(s)), life - 1);
}
