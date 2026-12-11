//! Retrace graveyard cast permission and mandatory discard-a-land additional
//! cost (CR 702.81a, 601.2b, 601.2h, 601.3, 118.8) at four seats, using
//! invented stand-in cards. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, INSTANT, LAND, SORCERY};
use gx_core::control::cast;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step, turn,
};
use gx_core::legal::{self, Sink, class, code, operand};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{FlexPip, Pips, Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const RETRACE_INST: u16 = 2;
const RETRACE_SORC: u16 = 3;
const RETRACE_HYBRID: u16 = 4;
const RETRACE_NOCOST: u16 = 5;
const COUNTER: u16 = 6;
const PLAIN_LAND: u16 = 7;
const NONLAND: u16 = 8;

const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];
const BLUE: Pips = [0, 1, 0, 0, 0, 0, 0, 0];
const FLEX_BG: [FlexPip; 1] = [FlexPip::hybrid(2, 4)];
const STACK_SPELL_TGT: [Target; 1] = [Target::plain(1 << 4, 0, false)];

const YARD: u8 = 9;
const RETRACE_FACE: u8 = 1;

fn retrace_code(s: u32) -> u32 {
    code(class::CAST, cast::operand(s as u16, RETRACE_FACE, YARD))
}
fn hand_code(s: u32) -> u32 {
    code(class::CAST, cast::operand(s as u16, 0, 0))
}
fn pick(s: u32) -> u32 {
    code(class::CHOOSE, s + operand::OBJECT_BASE)
}

struct Book {
    ret: [Op; 2],
    counter_ops: [Op; 4],
    retrace: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut counter_ops) = ([Op::ZERO; 2], [Op::ZERO; 4]);
        assemble("RET", &mut ret).unwrap();
        assemble("COUNTER r0\nRET", &mut counter_ops).unwrap();
        Self {
            ret,
            counter_ops,
            retrace: [Casting { flags: flag::RETRACE, ..Default::default() }],
        }
    }

    fn spell_of(&self, id: u16) -> Option<Spell<'_>> {
        let (cost, timing, targets, ops): (Pips, Timing, &[Target], &[Op]) = match id {
            RETRACE_INST => (ONE, Timing::Instant, &[], &self.ret),
            RETRACE_SORC => (ONE, Timing::Sorcery, &[], &self.ret),
            RETRACE_HYBRID | RETRACE_NOCOST => ([0; 8], Timing::Instant, &[], &self.ret),
            COUNTER => (BLUE, Timing::Instant, &STACK_SPELL_TGT, &self.counter_ops),
            _ => return None,
        };
        Some(Spell { cost, timing, targets, ops, regs: 1, routine: id + 100, ..Spell::EMPTY })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, no_cost) = match card {
            RETRACE_INST | RETRACE_HYBRID | COUNTER => (INSTANT, false),
            RETRACE_SORC => (SORCERY, false),
            RETRACE_NOCOST => (INSTANT, true),
            PLAIN_LAND => (LAND, true),
            NONLAND => (ARTIFACT, false),
            _ => (0, false),
        };
        Face { types, no_cost, name: u32::from(card) + 1, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> { self.spell_of(card) }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> { r.checked_sub(100).and_then(|c| self.spell_of(c)) }
    fn has_casting(&self) -> bool { true }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if matches!(card, RETRACE_INST | RETRACE_SORC | RETRACE_HYBRID | RETRACE_NOCOST) { &self.retrace } else { &[] }
    }
    fn has_flex_pips(&self) -> bool { true }
    fn flex_pips(&self, card: u16, _: u8) -> &[FlexPip] {
        if card == RETRACE_HYBRID { &FLEX_BG } else { &[] }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        w.g.turn_plan.active = 0;
        w.g.turn_plan.cursor = gx_core::control::step::id::MAIN1;
        w.g.turn_plan.turn_no = 1;
        for s in w.g.seats.iter_mut() { s.life = 40; }
        w.g.header.seat_fields[0] = 4;
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn enter_main1(&mut self) -> Decision {
        self.with(|cx| turn::enter(cx, gx_core::control::step::id::MAIN1)).unwrap();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap() {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn put(&mut self, card: u16, seat: u8, z: u8) -> u32 {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        u32::from(o.slot)
    }

    fn grave(&mut self, seat: u8, card: u16) -> u32 { self.put(card, seat, zone::graveyard(seat as usize)) }
    fn hand(&mut self, seat: u8, card: u16) -> u32 { self.put(card, seat, zone::hand(seat as usize)) }

    fn pool(&mut self, seat: u8, ty: u8, n: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut out = [0u32; 64];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(64)].to_vec()
    }

    fn choose(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.list(d);
        let idx = codes.iter().position(|&c| c == want).unwrap_or_else(|| panic!("{want:#x} not in {codes:#x?}"));
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, idx as u16).unwrap();
        assert_eq!(armed.disarm(), 0);
        match o {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)].to_vec()
    }

    fn pass_all(&mut self, mut d: Decision) -> Decision {
        for _ in 0..4 { d = self.choose(&d, code(class::PASS, 0)); }
        d
    }

    fn zone_of(&self, slot: u32) -> u8 { self.g.slots[slot as usize].zone }
}

/// CR 702.81a: offered from owner's graveyard only with a land in own hand
/// (not empty hand, not nonland-only, not foreign land/spell, not no-cost).
#[test]
fn retrace_listing_guards_land_in_hand_and_owner_graveyard() {
    let mut w = World::new();
    let spell = w.grave(0, RETRACE_INST);
    let foreign_spell = w.grave(1, RETRACE_INST);
    let nocost = w.grave(0, RETRACE_NOCOST);
    w.pool(0, 5, 1);
    w.pool(1, 5, 1);

    assert!(!w.casts(0).contains(&retrace_code(spell)));
    let _relic = w.hand(0, NONLAND);
    assert!(!w.casts(0).contains(&retrace_code(spell)));
    let _opp_land = w.hand(1, PLAIN_LAND);
    assert!(!w.casts(0).contains(&retrace_code(spell)));

    let _my_land = w.hand(0, PLAIN_LAND);
    let listed = w.casts(0);
    assert!(listed.contains(&retrace_code(spell)));
    assert!(!listed.contains(&retrace_code(foreign_spell)));
    assert!(!listed.contains(&retrace_code(nocost)));
}

/// CR 702.81a, 601.2h: retrace prompts only own land cards in hand, discards
/// the chosen land, returns the spell to owner's graveyard (not exile), and
/// allows retracing again while another land remains in hand.
#[test]
fn retrace_cast_discards_land_resolves_to_graveyard_and_recasts() {
    let mut w = World::new();
    let spell = w.grave(0, RETRACE_INST);
    let (land1, land2) = (w.hand(0, PLAIN_LAND), w.hand(0, PLAIN_LAND));
    let (nonland, opp_land) = (w.hand(0, NONLAND), w.hand(1, PLAIN_LAND));
    w.pool(0, 5, 3);
    let d = w.enter_main1();

    let d_cost = w.choose(&d, retrace_code(spell));
    assert_eq!((d_cost.kind, d_cost.topic), (DecisionKind::Choose, Topic::Permanent));
    let picks = w.list(&d_cost);
    assert_eq!(picks, vec![pick(land1), pick(land2)]);
    assert!(!picks.contains(&pick(nonland)) && !picks.contains(&pick(opp_land)));

    let d_prio = w.choose(&d_cost, pick(land1));
    assert_eq!(d_prio.kind, DecisionKind::Priority);
    assert_eq!(w.zone_of(land1), zone::graveyard(0));
    assert_eq!(w.zone_of(spell), zone::stack(4));

    let d_after = w.pass_all(d_prio);
    assert_eq!(w.zone_of(spell), zone::graveyard(0));

    assert!(w.casts(0).contains(&retrace_code(spell)));
    let d_cost2 = w.choose(&d_after, retrace_code(spell));
    assert_eq!(w.list(&d_cost2), vec![pick(land2)]);
    let d_prio2 = w.choose(&d_cost2, pick(land2));
    let _ = w.pass_all(d_prio2);
    assert_eq!(w.zone_of(land2), zone::graveyard(0));
    assert_eq!(w.zone_of(spell), zone::graveyard(0));
    assert!(!w.casts(0).contains(&retrace_code(spell)));
}

/// CR 702.81a, 701.5a: a countered spell cast with retrace returns to its
/// owner's graveyard (not exile) and can be cast again with another land.
#[test]
fn countered_retrace_spell_returns_to_graveyard() {
    let mut w = World::new();
    let spell = w.grave(0, RETRACE_INST);
    let (land1, _land2) = (w.hand(0, PLAIN_LAND), w.hand(0, PLAIN_LAND));
    let counter = w.hand(1, COUNTER);
    w.pool(0, 5, 2);
    w.pool(1, 1, 1);
    let d = w.enter_main1();

    let d_cost = w.choose(&d, retrace_code(spell));
    let d_p0 = w.choose(&d_cost, pick(land1));
    let d_opp = w.choose(&d_p0, code(class::PASS, 0));
    assert_eq!(d_opp.seat, 1);
    let d_tgt = w.choose(&d_opp, hand_code(counter));
    let d_stack = w.choose(&d_tgt, pick(spell));
    let _ = w.pass_all(d_stack);

    assert_eq!(w.zone_of(spell), zone::graveyard(0));
    assert!(w.casts(0).contains(&retrace_code(spell)));
}

/// CR 702.81a: normal hand cast neither requires nor discards a land; hybrid
/// retrace pays printed flex pips; sorcery retrace obeys sorcery timing.
#[test]
fn hand_cast_hybrid_and_sorcery_timing() {
    let mut w = World::new();
    let (spell, land) = (w.hand(0, RETRACE_INST), w.hand(0, PLAIN_LAND));
    w.pool(0, 5, 1);
    let d = w.enter_main1();
    assert!(w.casts(0).contains(&hand_code(spell)) && !w.casts(0).contains(&retrace_code(spell)));
    assert_eq!(w.choose(&d, hand_code(spell)).kind, DecisionKind::Priority);
    assert_eq!(w.zone_of(land), zone::hand(0));

    let mut wh = World::new();
    let (hspell, hland) = (wh.grave(0, RETRACE_HYBRID), wh.hand(0, PLAIN_LAND));
    wh.pool(0, 4, 1);
    let dh = wh.enter_main1();
    assert!(wh.casts(0).contains(&retrace_code(hspell)));
    let mut dc = wh.choose(&dh, retrace_code(hspell));
    if dc.topic == Topic::Announce {
        let opt = wh.list(&dc)[0];
        dc = wh.choose(&dc, opt);
    }
    assert_eq!(dc.topic, Topic::Permanent);
    assert_eq!(wh.choose(&dc, pick(hland)).kind, DecisionKind::Priority);
    assert_eq!(wh.zone_of(hland), zone::graveyard(0));
    assert_eq!(wh.zone_of(hspell), zone::stack(4));

    let mut ws = World::new();
    let (sorc, inst) = (ws.grave(0, RETRACE_SORC), ws.hand(0, RETRACE_INST));
    let (_l0, opp_sorc, _l1) = (ws.hand(0, PLAIN_LAND), ws.grave(1, RETRACE_SORC), ws.hand(1, PLAIN_LAND));
    ws.pool(0, 5, 2);
    ws.pool(1, 5, 1);
    let ds = ws.enter_main1();
    assert!(ws.casts(0).contains(&retrace_code(sorc)) && !ws.casts(1).contains(&retrace_code(opp_sorc)));
    let _ = ws.choose(&ds, hand_code(inst));
    assert!(!ws.casts(0).contains(&retrace_code(sorc)));
}
