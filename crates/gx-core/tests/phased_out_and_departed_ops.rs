//! Regression tests for #1398 items 14, 15, and 17:
//! - Item 14 (CR 702.26b): non-phasing `exec` opcodes treat phased-out
//!   battlefield permanents as though they do not exist, while `PHASE_IN`
//!   still phases them back in.
//! - Item 15 (CR 800.4a): `SHUFFLE`, `DESIGNATE`/`UNDESIGNATE` (including Ring
//!   tempting), `COPY_STACK_OBJECT`, and `CREATE_EMBLEM` do nothing for a
//!   departed seat.
//! - Item 17 (CR 400.7e): `EventGroup` triggered-ability `MOVE`, `EXILE`, and
//!   `PUT_ONTO_BATTLEFIELD` track the triggering object into a public
//!   destination zone while it remains there, stop tracking once it leaves
//!   that zone or if it moved to a hidden zone, and preserve `GET` LKI reads.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, INSTANT};
use gx_core::act;
use gx_core::control::combat::require::{OBJ_SUSPECT, RING_TEMPT_ACT, RING_TEMPT_STEP, SUSPECT};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work, zone_code};
use gx_prog::filter::{Filter, MAX_WORDS, prop};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit::{dur, face_change};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, designation, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{
    Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, attach, layer, layout,
};
use gx_view::derive::PullCx;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const CARD_ALPHA: u16 = 10;
const CARD_DFC: u16 = 11;
const CARD_GEAR: u16 = 12;
const CARD_BOLT: u16 = 13;
const CARD_EMBLEM: u16 = 14;
const CARD_EXILE_WATCHER: u16 = 20;
const CARD_MOVE_WATCHER: u16 = 21;
const CARD_RETURN_WATCHER: u16 = 22;
const CARD_HAND_WATCHER: u16 = 23;
const CARD_LKI_EXILE_WATCHER: u16 = 24;

const RT_EXILE_GROUP: u16 = 0x6101;
const RT_MOVE_GROUP: u16 = 0x6102;
const RT_RETURN_GROUP: u16 = 0x6103;
const RT_HAND_GROUP: u16 = 0x6104;
const RT_LKI_EXILE_GROUP: u16 = 0x6105;

const DECK: [u16; 30] = [FILL; 30];

fn asm_ops<const N: usize>(text: &str) -> [Instr; N] {
    let mut ops = [Instr::ZERO; N];
    assemble(text, &mut ops).expect("assembles");
    ops
}

struct TestBook {
    exile_ops: [Instr; 8],
    move_ops: [Instr; 8],
    return_ops: [Instr; 8],
    lki_exile_ops: [Instr; 12],
    group_consts: [u32; MAX_WORDS],
    group_consts_len: usize,
}

impl TestBook {
    fn new() -> Self {
        let move_asm = format!(
            "FOR_EACH_OBJ r0, #0, #3\nMOVE r0, #{}, #{}\nNEXT #0\nRET",
            zone_code::EXILE,
            Cause::Effect as u8,
        );
        let lki_asm = format!(
            "FOR_EACH_OBJ r0, #0, #5\nGET r1, r0, #{}\nGAIN_LIFE ctx.controller, r1\nEXILE r0\nNEXT #0\nRET",
            prop::POWER,
        );
        let mut group_consts = [0u32; MAX_WORDS];
        let group_consts_len = Filter::EVENT_GROUP.encode(&mut group_consts);
        Self {
            exile_ops: asm_ops("FOR_EACH_OBJ r0, #0, #3\nEXILE r0\nNEXT #0\nRET"),
            move_ops: asm_ops(&move_asm),
            return_ops: asm_ops(
                "FOR_EACH_OBJ r0, #0, #4\nGET r1, r0, #5\nPUT_ONTO_BATTLEFIELD r0, r1, #0\nNEXT #0\nRET",
            ),
            lki_exile_ops: asm_ops(&lki_asm),
            group_consts,
            group_consts_len,
        }
    }

    fn consts(&self) -> &[u32] {
        &self.group_consts[..self.group_consts_len]
    }
}

impl Program for TestBook {
    fn face(&self, card: u16, face: u8) -> Face {
        let f = |types, p, t, name, att| Face {
            types,
            power: p,
            toughness: t,
            name,
            attach: att,
            ..Face::default()
        };
        match (card, face) {
            (CARD_ALPHA, 0) => f(CREATURE, 3, 3, u32::from(card), 0),
            (CARD_DFC, 0) => f(CREATURE, 2, 2, 110, 0),
            (CARD_DFC, 1) => f(CREATURE, 4, 4, 111, 0),
            (CARD_GEAR, 0) => f(ARTIFACT, 0, 0, u32::from(card), attach::EQUIPMENT),
            (CARD_BOLT, 0) => f(INSTANT, 0, 0, u32::from(card), 0),
            (CARD_EMBLEM, 0) => f(0, 0, 0, u32::from(card), 0),
            (
                CARD_EXILE_WATCHER
                | CARD_MOVE_WATCHER
                | CARD_RETURN_WATCHER
                | CARD_HAND_WATCHER
                | CARD_LKI_EXILE_WATCHER,
                0,
            ) => f(ENCHANTMENT, 0, 0, u32::from(card), 0),
            _ => Face::default(),
        }
    }

    fn layout(&self, card: u16) -> u8 {
        if card == CARD_DFC {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _routine: u16, i: u8) -> Option<Part> {
        let mk = |layer, op, p, t| Part {
            ext: 0,
            layer,
            op,
            arg: 0,
            p,
            t,
            from_regs: false,
            cda: false,
            filter: CeFilter::default(),
        };
        match i {
            0 => Some(mk(layer::L7C, CeOp::ModPt, 2, 2)),
            1 => Some(mk(layer::L6, CeOp::Rule, SUSPECT, 0)),
            _ => None,
        }
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        let mk = |on, ops, routine, regs| {
            Some(Trigger {
                on,
                seat: seat::ANY,
                this: this::ANY | this::BATCH | this::GROUP,
                filter: Filter::ANY,
                effect: Spell {
                    ops,
                    consts: self.consts(),
                    routine,
                    regs,
                    ..Spell::EMPTY
                },
            })
        };
        match card {
            CARD_EXILE_WATCHER => mk(On::Die, &self.exile_ops, RT_EXILE_GROUP, 1),
            CARD_MOVE_WATCHER => mk(On::Die, &self.move_ops, RT_MOVE_GROUP, 1),
            CARD_RETURN_WATCHER => mk(On::Die, &self.return_ops, RT_RETURN_GROUP, 2),
            CARD_HAND_WATCHER => mk(On::LeaveToHand, &self.exile_ops, RT_HAND_GROUP, 1),
            CARD_LKI_EXILE_WATCHER => mk(On::Die, &self.lki_exile_ops, RT_LKI_EXILE_GROUP, 2),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_EXILE_GROUP => self.trigger(CARD_EXILE_WATCHER, 0, 0),
            RT_MOVE_GROUP => self.trigger(CARD_MOVE_WATCHER, 0, 0),
            RT_RETURN_GROUP => self.trigger(CARD_RETURN_WATCHER, 0, 0),
            RT_HAND_GROUP => self.trigger(CARD_HAND_WATCHER, 0, 0),
            RT_LKI_EXILE_GROUP => self.trigger(CARD_LKI_EXILE_WATCHER, 0, 0),
            _ => None,
        }
    }
}

struct CountingLog {
    events: usize,
}

impl FullLog for CountingLog {
    fn append(&mut self, _: &Event) {
        self.events += 1;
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

struct NoChance;

impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: TestBook,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        g.set_rng(&Xoshiro256::from_seed(42));
        for s in 0..4 {
            g.seats[s].life = 40;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: TestBook::new(),
        }
    }

    fn create_in(&mut self, slot: u16, card: u16, owner: u8, to: u8) -> u32 {
        let ev = Event::zone_move(
            0,
            u32::from(slot) | u32::from(card) << 16,
            pack_dest(to, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.emit_one(ev);
        ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
        .to_u32()
    }

    fn emit_one(&mut self, ev: Event) {
        let mut log = CountingLog { events: 0 };
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut log, &ev, &[]).expect("emit");
    }

    fn run_chance<C: ChanceSource>(
        &mut self,
        chance: &mut C,
        text: &str,
        regs: &[u32],
        ctx: Context,
    ) -> Result<([u32; 8], u8, usize), ExecError> {
        let mut ops = [Instr::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 256];
        let mut log = CountingLog { events: 0 };
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&self.book, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, C>(
            &mut self.g,
            &mut self.d,
            &mut log,
            chance,
            &routine,
            1000,
        );
        let out = (ex.regs.r, ex.regs.dead, log.events);
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| out)
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<([u32; 8], u8, usize), ExecError> {
        self.run_chance(&mut StoreRng, text, regs, Context::seats(0, 0))
    }

    fn live_ce_count(&self) -> usize {
        self.g
            .ce
            .iter()
            .enumerate()
            .filter(|&(k, _)| self.g.ce_free[k / 32] & (1 << (k % 32)) == 0)
            .count()
    }
}

fn zseg(g: &St, z: u8) -> &[u16] {
    zone::segment(&g.order, &g.zones, &n4::ZONE_HEADER_IDX, z)
}

fn counters_of(g: &St, si: usize, id: u8) -> u32 {
    let s = &g.slots[si];
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        if c != 0 && (c & 0xff) as u8 == id {
            return c >> 8;
        }
    }
    0
}

// =========================================================================
// Item 1 (#1398 item 14): Phased-out permanent guards (CR 702.26b)
// =========================================================================

#[test]
fn phased_out_permanent_is_untouched_by_non_phasing_opcodes() {
    let mut w = World::new();
    let bf = zone::battlefield(4);

    let perm = w.create_in(0, CARD_ALPHA, 0, bf);
    let untapped = w.create_in(1, CARD_ALPHA, 0, bf);
    let live_cr = w.create_in(2, CARD_ALPHA, 0, bf);
    let face_down = w.create_in(3, CARD_ALPHA, 0, bf);
    let dfc = w.create_in(4, CARD_DFC, 0, bf);
    let gear_attached = w.create_in(5, CARD_GEAR, 0, bf);
    let gear_live = w.create_in(6, CARD_GEAR, 0, bf);
    let gear_out = w.create_in(7, CARD_GEAR, 0, bf);

    let cw = u32::from(counter::PLUS_ONE) | (3u32 << 8);
    w.emit_one(Event::new(K::AddCounters, 0).with_a(perm).with_c(cw));
    w.emit_one(Event::new(K::AddCounters, 0).with_a(live_cr).with_c(cw));
    w.emit_one(
        Event::new(K::MarkDamage, 0)
            .with_a(perm)
            .with_b(live_cr)
            .with_c(2),
    );
    w.emit_one(Event::tap(0, perm));
    w.emit_one(Event::new(K::TurnFaceDown, 0).with_a(face_down));
    w.emit_one(Event::new(K::Attach, 0).with_a(gear_attached).with_b(perm));
    let suspect_asm = format!("ADD_EFFECT #1, r0, #{}\nRET", dur::INDEFINITE);
    w.run(&suspect_asm, &[perm]).expect("suspect perm");
    assert_eq!(w.g.slots[0].damage, 2);
    assert_eq!(w.live_ce_count(), 1);

    for obj in [perm, untapped, face_down, dfc, gear_attached, gear_out] {
        w.emit_one(Event::new(K::PhaseOut, 0).with_a(obj));
    }

    // 1) MOVE
    let move_asm = format!(
        "MOVE r0, #{}, #{}\nRET",
        zone_code::GRAVEYARD,
        Cause::Effect as u8
    );
    assert_eq!(w.run(&move_asm, &[perm]).unwrap().2, 0, "MOVE");
    assert_eq!(w.g.slots[0].zone, bf);

    // 2) TAP / UNTAP
    assert_eq!(w.run("TAP r0\nRET", &[untapped]).unwrap().2, 0, "TAP");
    assert_eq!(w.g.slots[1].status & status::TAPPED, 0);
    assert_eq!(w.run("UNTAP r0\nRET", &[perm]).unwrap().2, 0, "UNTAP");
    assert_ne!(w.g.slots[0].status & status::TAPPED, 0);

    // 3) ADD_COUNTERS / REMOVE_COUNTERS / MOVE_COUNTERS
    let add_c = format!("ADD_COUNTERS r0, #{}, #2\nRET", counter::PLUS_ONE);
    let rem_c = format!("REMOVE_COUNTERS r0, #{}, #2\nRET", counter::PLUS_ONE);
    let mv_c = format!("MOVE_COUNTERS r0, r1, #{}\nRET", counter::PLUS_ONE);
    assert_eq!(w.run(&add_c, &[perm]).unwrap().2, 0, "ADD_COUNTERS");
    assert_eq!(w.run(&rem_c, &[perm]).unwrap().2, 0, "REMOVE_COUNTERS");
    assert_eq!(w.run(&mv_c, &[perm, live_cr]).unwrap().2, 0, "MOVE_C from");
    assert_eq!(w.run(&mv_c, &[live_cr, perm]).unwrap().2, 0, "MOVE_C to");
    assert_eq!(counters_of(&w.g, 0, counter::PLUS_ONE), 3);
    assert_eq!(counters_of(&w.g, 2, counter::PLUS_ONE), 3);

    // 4) REMOVE_DAMAGE
    assert_eq!(w.run("REMOVE_DAMAGE r0, #2\nRET", &[perm]).unwrap().2, 0);
    assert_eq!(w.g.slots[0].damage, 2);

    // 5) TURN_FACE_UP / SET_FACE
    assert_eq!(w.run("TURN_FACE_UP r0\nRET", &[face_down]).unwrap().2, 0);
    assert_ne!(w.g.slots[3].status & status::FACE_DOWN, 0);
    let set_face = format!("SET_FACE r0, #{}, #1\nRET", face_change::TRANSFORM);
    assert_eq!(w.run(&set_face, &[dfc]).unwrap().2, 0);
    assert_eq!(w.g.slots[4].face, 0);

    // 6) ATTACH_TO (both directions) / UNATTACH
    assert_eq!(
        w.run("ATTACH_TO r0, r1\nRET", &[gear_live, perm])
            .unwrap()
            .2,
        0
    );
    assert_eq!(w.g.slots[6].attached, ObjRef::NONE.to_u32());
    assert_eq!(
        w.run("ATTACH_TO r0, r1\nRET", &[gear_out, live_cr])
            .unwrap()
            .2,
        0
    );
    assert_eq!(w.g.slots[7].attached, ObjRef::NONE.to_u32());
    assert_eq!(w.run("UNATTACH r0\nRET", &[gear_attached]).unwrap().2, 0);
    assert_eq!(w.g.slots[5].attached, perm);

    // 7) ADD_EFFECT (targeted scope + WHILE_ON_BATTLEFIELD with phased-out source)
    let add_eff = format!("ADD_EFFECT #0, r0, #{}\nRET", dur::END_OF_TURN);
    assert_eq!(w.run(&add_eff, &[perm]).unwrap().2, 0);
    let mut src_ctx = Context::seats(0, 0);
    src_ctx.slots[gx_prog::op::Ctx::Source as usize] = perm;
    let while_eff = format!("ADD_EFFECT #0, r0, #{}\nRET", dur::WHILE_ON_BATTLEFIELD);
    assert_eq!(
        w.run_chance(&mut StoreRng, &while_eff, &[live_cr], src_ctx)
            .unwrap()
            .2,
        0
    );
    assert_eq!(w.live_ce_count(), 1);

    // 8) UNDESIGNATE OBJ_SUSPECT on phased-out permanent
    let unsusp = format!("UNDESIGNATE r0, #{}\nRET", OBJ_SUSPECT);
    assert_eq!(w.run(&unsusp, &[perm]).unwrap().2, 0);
    assert_eq!(w.live_ce_count(), 1);

    // 9) Positive guard: PHASE_IN MUST still work!
    assert!(w.run("PHASE_IN r0\nRET", &[perm]).unwrap().2 > 0);
    assert_eq!(w.g.slots[0].status & status::PHASED_OUT, 0);
}

/// CR 611.2b, 614.17: "for as long as it has a counter on it" never begins on an object that did not get
/// the counter; it does with one there, or with one put on it in the same batch.
#[test]
fn an_effect_while_it_has_a_counter_never_begins_without_one() {
    let mut w = World::new();
    let bare = w.create_in(0, CARD_ALPHA, 0, zone::battlefield(4));
    let with = w.create_in(1, CARD_ALPHA, 0, zone::battlefield(4));
    let both = w.create_in(2, CARD_ALPHA, 0, zone::battlefield(4));
    let id = u16::from(counter::PLUS_ONE);
    let put = format!("ADD_COUNTERS r0, #{id}, #1\n");
    let eff = format!("ADD_EFFECT #0, r0, #{}\nRET", dur::WHILE_COUNTER as u16 | id << 8);
    w.run(&eff, &[bare]).unwrap();
    assert_eq!(w.live_ce_count(), 0, "no counter");
    w.run(&format!("{put}RET"), &[with]).unwrap();
    w.run(&eff, &[with]).unwrap();
    assert_eq!(w.live_ce_count(), 1, "a counter is there");
    w.run(&format!("{put}{eff}"), &[both]).unwrap();
    assert_eq!(w.live_ce_count(), 2, "a counter in the same batch");
}

// =========================================================================
// Item 2 (#1398 item 15): Departed-seat guards (CR 800.4a)
// =========================================================================

#[test]
fn departed_seat_is_ignored_by_shuffle_designate_copy_and_emblem() {
    let mut w = World::new();
    let lib1 = zone::library(1);
    let stack = zone::stack(4);
    let cmd = zone::command(4);

    w.create_in(0, CARD_ALPHA, 1, lib1);
    w.create_in(1, CARD_DFC, 1, lib1);
    let spell = w.create_in(2, CARD_BOLT, 0, stack);
    w.emit_one(
        Event::new(K::Designate, 0)
            .with_seat(1)
            .with_c(u32::from(designation::CITYS_BLESSING)),
    );
    let lib_before: Vec<u16> = zseg(&w.g, lib1).to_vec();

    // Seat 1 leaves the game.
    w.emit_one(Event::new(K::SeatLeaves, 0).with_b(1u32 << 1));

    // 1) SHUFFLE departed seat (with NoChance so any draw fails loudly).
    let (_, _, evs) = w
        .run_chance(&mut NoChance, "SHUFFLE r0\nRET", &[1], Context::seats(0, 0))
        .expect("SHUFFLE on departed seat must no-op");
    assert_eq!(evs, 0);
    assert_eq!(zseg(&w.g, lib1), lib_before.as_slice());

    // 2) DESIGNATE (Monarch, Ring tempt step/act) and UNDESIGNATE on departed seat.
    let monarch = format!("DESIGNATE r0, #{}, #0\nRET", designation::MONARCH);
    assert_eq!(w.run(&monarch, &[1]).unwrap().2, 0);
    assert_eq!(w.g.seats[1].designations & (1 << designation::MONARCH), 0);

    let ring_step = format!("DESIGNATE r0, #{}, #{}\nRET", RING_TEMPT_STEP, CARD_EMBLEM);
    assert_eq!(w.run(&ring_step, &[1]).unwrap().2, 0);
    assert!(zseg(&w.g, cmd).is_empty());

    let ring_act = format!("DESIGNATE r0, #{}, #0\nRET", RING_TEMPT_ACT);
    assert_eq!(w.run(&ring_act, &[1]).unwrap().2, 0);

    let undesig = format!("UNDESIGNATE r0, #{}\nRET", designation::CITYS_BLESSING);
    assert_eq!(w.run(&undesig, &[1]).unwrap().2, 0);

    // 3) COPY_STACK_OBJECT controlled by departed seat must no-op and kill dst.
    let stack_before = zseg(&w.g, stack).len();
    let (_, dead, evs) = w
        .run("COPY_STACK_OBJECT r0, r1, r2\nRET", &[99, spell, 1])
        .unwrap();
    assert_eq!(evs, 0);
    assert_ne!(dead & 1, 0, "COPY_STACK_OBJECT for departed seat kills dst");
    assert_eq!(zseg(&w.g, stack).len(), stack_before);

    // 4) CREATE_EMBLEM for departed seat must no-op.
    let emb = format!("CREATE_EMBLEM #{}, r0\nRET", CARD_EMBLEM);
    assert_eq!(w.run(&emb, &[1]).unwrap().2, 0);
    assert!(zseg(&w.g, cmd).is_empty());
}

// =========================================================================
// Item 3 (#1398 item 17): EventGroup CR 400.7e public-zone tracking
// =========================================================================

struct Game<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a TestBook,
}

impl<'a> Game<'a> {
    fn main1(book: &'a TestBook) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(99));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        let mut game = Self { g, d, x, book };
        game.drive_until(|g, kind| {
            kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1
        });
        game
    }

    fn drive_until(&mut self, stop: impl Fn(&St, DecisionKind) -> bool) {
        let Outcome::Decision(mut dec) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if stop(&self.g, dec.kind) {
                return;
            }
            match apply::<NoJournal, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
                dec.tag,
                0,
            )
            .expect("apply")
            {
                Outcome::Decision(next) => dec = next,
                other => panic!("unexpected {other:?}"),
            }
        }
        panic!("drive limit");
    }

    fn act_one(&mut self, ev: Event) {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
    }

    fn spawn(&mut self, card: u16, owner: u8) -> u16 {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot") as u16;
        let ev = Event::zone_move(
            0,
            u32::from(slot) | u32::from(card) << 16,
            pack_dest(zone::battlefield(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act_one(ev);
        slot
    }

    fn move_to(&mut self, slot: u16, to: u8, cause: Cause) {
        let obj = ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
        .to_u32();
        self.act_one(Event::zone_move(0, obj, pack_dest(to, Pos::Top), cause));
    }

    fn resolve_all(&mut self) {
        self.drive_until(|g, kind| {
            kind == DecisionKind::Priority
                && zseg(g, zone::stack(4)).is_empty()
                && (0..g.pending.len()).all(|i| zone::bit(&g.pending_free, i))
        });
    }
}

#[test]
fn event_group_tracks_dying_creature_into_public_graveyard_for_exile_move_and_return() {
    let book = TestBook::new();
    for (watcher, expected_zone, label) in [
        (CARD_EXILE_WATCHER, zone::exile(4), "EXILE"),
        (CARD_MOVE_WATCHER, zone::exile(4), "MOVE"),
        (
            CARD_RETURN_WATCHER,
            zone::battlefield(4),
            "PUT_ONTO_BATTLEFIELD",
        ),
    ] {
        let mut game = Game::main1(&book);
        game.spawn(watcher, 0);
        let victim = game.spawn(CARD_ALPHA, 1);
        game.move_to(victim, zone::graveyard(1), Cause::Destroy);
        assert_eq!(game.g.slots[usize::from(victim)].zone, zone::graveyard(1));
        game.resolve_all();
        assert_eq!(
            game.g.slots[usize::from(victim)].zone,
            expected_zone,
            "{label} on EventGroup l.old must track creature into graveyard"
        );
    }
}

#[test]
fn event_group_stops_tracking_when_object_left_public_zone_before_resolution() {
    let book = TestBook::new();
    let mut game = Game::main1(&book);
    game.spawn(CARD_EXILE_WATCHER, 0);
    let victim = game.spawn(CARD_ALPHA, 1);

    game.move_to(victim, zone::graveyard(1), Cause::Destroy);
    game.move_to(victim, zone::hand(1), Cause::Effect);
    assert_eq!(game.g.slots[usize::from(victim)].zone, zone::hand(1));

    game.resolve_all();
    assert_eq!(
        game.g.slots[usize::from(victim)].zone,
        zone::hand(1),
        "trigger must NOT track object after it left the public zone it entered"
    );
}

#[test]
fn event_group_does_not_track_into_hidden_hand_zone() {
    let book = TestBook::new();
    let mut game = Game::main1(&book);
    game.spawn(CARD_HAND_WATCHER, 0);
    let victim = game.spawn(CARD_ALPHA, 1);

    game.move_to(victim, zone::hand(1), Cause::Effect);
    assert_eq!(game.g.slots[usize::from(victim)].zone, zone::hand(1));

    game.resolve_all();
    assert_eq!(
        game.g.slots[usize::from(victim)].zone,
        zone::hand(1),
        "CR 400.7e: EventGroup trigger must NOT track into hidden zone (hand)"
    );
}

#[test]
fn event_group_get_reads_pre_move_lki_before_public_zone_exile() {
    let book = TestBook::new();
    let mut game = Game::main1(&book);
    game.spawn(CARD_LKI_EXILE_WATCHER, 0);
    let victim = game.spawn(CARD_ALPHA, 1);
    let victim_ref = ObjRef {
        slot: victim,
        incarnation: game.g.slots[usize::from(victim)].incarnation,
    }
    .to_u32();

    // Two +1/+1 counters make pre-move LKI power 5 (vs base 3 in graveyard).
    let cw = u32::from(counter::PLUS_ONE) | (2u32 << 8);
    game.act_one(Event::new(K::AddCounters, 0).with_a(victim_ref).with_c(cw));
    let life_before = game.g.seats[0].life;

    game.move_to(victim, zone::graveyard(1), Cause::Destroy);
    game.resolve_all();

    assert_eq!(
        game.g.seats[0].life,
        life_before + 5,
        "GET on EventGroup l.old must still read pre-move LKI power (5, not base 3)"
    );
    assert_eq!(
        game.g.slots[usize::from(victim)].zone,
        zone::exile(4),
        "EXILE after GET must still track and exile the card from graveyard"
    );
}
