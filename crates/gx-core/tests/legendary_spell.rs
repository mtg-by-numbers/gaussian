//! Legendary instants and sorceries require controlling a phased-in legendary
//! creature or legendary planeswalker: from hand, via flashback, when cast
//! during a resolution (including transformed back faces), and at the 601.2e
//! legality check (CR 205.4e, 601.2e, 608.2g, 702.26b, 702.34a).
//!
//! Invented cards:
//! - "Stub Oath": legendary sorcery costing `{0}` with flashback `{0}`.
//! - "Stub Spark": legendary instant costing `{0}` with flashback `{0}`.
//! - "Stub Bear": plain 2/2 creature.
//! - "Stub Crown": legendary artifact (not a creature or planeswalker).
//! - "Stub King": legendary 3/3 creature.
//! - "Stub Seer": legendary planeswalker.
//! - "Stub Surge": `{0}` instant whose routine casts `k0` from exile for free.
//! - "Stub Shift": `{0}` instant whose routine casts `k0` transformed for free.
//! - "Stub Mirror": transforming card whose back face is a legendary instant.
//! - "Stub Bolt": targeted legendary instant costing `{0}`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT, PLANESWALKER, SORCERY};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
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
const BEAR: u16 = 4;
const CROWN: u16 = 5;
const KING: u16 = 6;
const SEER: u16 = 7;
const SURGE: u16 = 8;
const SHIFT: u16 = 9;
const MIRROR: u16 = 10;
const BOLT: u16 = 11;

const FLASHBACK: u8 = 8;
const ANY_PLAYER: [Target; 1] = [Target::plain(0, 0, true)];

struct Book {
    ret: [Op; 2],
    cast_free: [Op; 8],
    cast_free_len: usize,
    cast_xform: [Op; 8],
    cast_xform_len: usize,
    consts: [u32; 4],
    flash: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut cast_free = [Op::ZERO; 8];
        let cast_free_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #1, #65535\nLOSE_LIFE ctx.controller, #1\nRET",
            &mut cast_free,
        )
        .unwrap()
            + 1;
        let mut cast_xform = [Op::ZERO; 8];
        let cast_xform_len = assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #33, #65535\nLOSE_LIFE ctx.controller, #1\nRET",
            &mut cast_xform,
        )
        .unwrap()
            + 1;
        Self {
            ret,
            cast_free,
            cast_free_len,
            cast_xform,
            cast_xform_len,
            consts: [0; 4],
            flash: [Casting {
                flags: flag::FLASHBACK,
                pips: [0; 8],
                ..Default::default()
            }],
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
            (SPARK, 0) => Some(Spell {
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
                ops: &self.cast_free[..self.cast_free_len],
                consts: &self.consts,
                regs: 0x18,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (SHIFT, 0) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.cast_xform[..self.cast_xform_len],
                consts: &self.consts,
                regs: 0x18,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (MIRROR, 1) => Some(Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.ret,
                regs: 1,
                routine: 100 + card,
                ..Spell::EMPTY
            }),
            (BOLT, 0) => Some(Spell {
                cost: [0; 8],
                targets: &ANY_PLAYER,
                timing: Timing::Instant,
                ops: &self.ret,
                regs: 1,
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
            (SPARK | BOLT, 0) => (INSTANT, LEGENDARY),
            (SURGE | SHIFT, 0) => (INSTANT, 0),
            (MIRROR, 0) => (CREATURE, 0),
            (MIRROR, 1) => (INSTANT, LEGENDARY),
            (BEAR, 0) => (CREATURE, 0),
            (CROWN, 0) => (ARTIFACT, LEGENDARY),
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
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            OATH | SPARK => &self.flash,
            _ => &[],
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn flash_code(slot: u16) -> u32 {
    code(class::CAST, cast::operand(slot, 0, FLASHBACK))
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
        w.g.set_rng(&Xoshiro256::from_seed(205));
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

    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n].to_vec()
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

    fn until_main_priority(&mut self) -> Decision {
        self.until_step(None, gx_core::control::step::id::MAIN1)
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

/// CR 205.4e + 702.34a: flashback of a legendary sorcery or instant requires
/// a phased-in legendary creature or legendary planeswalker controlled by the
/// caster.
#[test]
fn flashback_legendary_spell_requires_controlled_legend() {
    let mut w = World::new();
    let d = w.until_main_priority();
    let s = d.seat;
    let opp = (s + 1) % 4;
    let bf = zone::battlefield(4);
    let gy = zone::graveyard(usize::from(s));

    let oath = w.put(400, OATH, s, gy);
    let spark = w.put(401, SPARK, s, gy);

    // No legendary creature or planeswalker: plain creature, legendary artifact,
    // and opponent's legendary creature do not satisfy CR 205.4e.
    w.put(410, BEAR, s, bf);
    w.put(411, CROWN, s, bf);
    w.put(412, KING, opp, bf);
    assert!(
        w.casts(s).is_empty(),
        "CR 205.4e: flashback of legendary spells requires a controlled legendary creature or planeswalker"
    );

    // Controlled legendary planeswalker unlocks both legendary spells.
    let seer = w.put(413, SEER, s, bf);
    assert_eq!(
        w.casts(s),
        vec![flash_code(oath.slot), flash_code(spark.slot)]
    );

    // Phasing out that planeswalker locks them again (CR 702.26b).
    w.em(|b| Event::new(K::PhaseOut, b).with_a(seer.to_u32()));
    assert!(
        w.casts(s).is_empty(),
        "CR 205.4e + 702.26b: phased-out legendary planeswalker does not satisfy the restriction"
    );

    // Controlled legendary creature unlocks them again.
    let king = w.put(414, KING, s, bf);
    assert_eq!(
        w.casts(s),
        vec![flash_code(oath.slot), flash_code(spark.slot)]
    );

    // Moving the legendary creature to the graveyard locks them again.
    let to_gy = pack_dest(gy, Pos::Top);
    w.em(|b| Event::zone_move(b, king.to_u32(), to_gy, Cause::Destroy));
    assert!(w.casts(s).is_empty());
}

/// CR 205.4e + 608.2g: casting a legendary instant or sorcery during another
/// spell's resolution (including without paying its mana cost or transformed
/// onto a legendary back face) requires a controlled legendary creature or
/// planeswalker. Without one, the card stays where it was and the routine goes
/// on; with one, it is cast onto the stack.
#[test]
fn a_resolution_cast_of_a_legendary_spell_needs_a_legend() {
    let mut w = World::new();
    let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
    let s = upkeep.seat;
    let hand = zone::hand(usize::from(s));
    let exile = zone::exile(4);
    let bf = zone::battlefield(4);

    let oath = w.put(400, OATH, s, exile);
    let surge1 = w.put(401, SURGE, s, hand);
    let surge2 = w.put(402, SURGE, s, hand);
    let mirror = w.put(403, MIRROR, s, exile);
    let shift1 = w.put(404, SHIFT, s, hand);
    let shift2 = w.put(405, SHIFT, s, hand);
    let d = w.until_step(Some(upkeep), gx_core::control::step::id::MAIN1);

    // Part 1: free resolution cast of a legendary sorcery from exile.
    w.book.consts = [oath.to_u32(), 0, 0, 0];
    let life = w.life(usize::from(s));
    let p = w.pick(&d, code(class::CAST, cast::operand(surge1.slot, 0, 0)));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let armed = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(
        w.g.slots[oath.slot as usize].zone, exile,
        "CR 205.4e: without a legend, CAST during resolution must not cast the legendary sorcery"
    );
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.life(usize::from(s)), life - 1, "routine must continue");

    // Part 2: free transformed resolution cast onto a legendary back-face instant.
    w.book.consts = [mirror.to_u32(), 0, 0, 0];
    let life = w.life(usize::from(s));
    let p = w.pick(&q, code(class::CAST, cast::operand(shift1.slot, 0, 0)));
    let armed = gx_alloc::check::arm();
    let q = w.pass_round(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.slots[mirror.slot as usize].zone, exile,
        "CR 205.4e: without a legend, transformed CAST onto a legendary back face must not cast"
    );
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.life(usize::from(s)), life - 1, "routine must continue");

    // With a controlled legendary creature, both resolution casts succeed.
    w.put(410, KING, s, bf);

    w.book.consts = [oath.to_u32(), 0, 0, 0];
    let p = w.pick(&q, code(class::CAST, cast::operand(surge2.slot, 0, 0)));
    let q = w.pass_round(p);
    assert_eq!(w.g.slots[oath.slot as usize].zone, zone::stack(4));
    assert_eq!(w.stack_len(), 1);
    let q = w.pass_round(q);
    assert_eq!(w.stack_len(), 0);

    w.book.consts = [mirror.to_u32(), 0, 0, 0];
    let p = w.pick(&q, code(class::CAST, cast::operand(shift2.slot, 0, 0)));
    let q = w.pass_round(p);
    assert_eq!(w.g.slots[mirror.slot as usize].zone, zone::stack(4));
    assert_eq!(w.stack_len(), 1);
    let _ = w.pass_round(q);
}

/// CR 205.4e + 601.2e: if the caster's only legendary creature leaves the
/// battlefield before the 601.2e legality check during announcement, the cast
/// is abandoned and the legendary spell returns to hand.
#[test]
fn a_legend_that_leaves_during_the_announcement_abandons_the_cast() {
    let mut w = World::new();
    let upkeep = w.until_step(None, gx_core::control::step::id::UPKEEP);
    let s = upkeep.seat;
    let hand = zone::hand(usize::from(s));
    let gy = zone::graveyard(usize::from(s));
    let bf = zone::battlefield(4);

    let bolt = w.put(420, BOLT, s, hand);
    let king = w.put(421, KING, s, bf);
    let d = w.until_step(Some(upkeep), gx_core::control::step::id::MAIN1);

    // Begin casting the targeted legendary instant: pauses at stage::TARGETS.
    let choose_tgt = w.pick(&d, code(class::CAST, cast::operand(bolt.slot, 0, 0)));
    assert_eq!(choose_tgt.kind, DecisionKind::Choose);
    assert_eq!(w.g.slots[bolt.slot as usize].zone, zone::stack(4));

    // The only controlled legend leaves before stage::CHECK (CR 601.2e).
    let to_gy = pack_dest(gy, Pos::Top);
    w.em(|b| Event::zone_move(b, king.to_u32(), to_gy, Cause::Destroy));

    // Choosing a legal target reaches stage::CHECK, which must abandon the cast.
    let armed = gx_alloc::check::arm();
    let after = decision(w.apply(&choose_tgt, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(
        w.g.slots[bolt.slot as usize].zone, hand,
        "CR 205.4e + 601.2e: cast must be abandoned and spell returned to hand when legend leaves"
    );
    assert_eq!(w.stack_len(), 0);
}
