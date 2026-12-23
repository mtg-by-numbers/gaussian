//! Ascend never grants the city's blessing from a lapsed control effect or an
//! uncleaned split departure (CR 702.131b, 702.131c, 611.2b, 800.4a; #1268).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, priority, step,
};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::emit::DECISION_PENDING;
use gx_state::event::{Event, EventKind as K, designation};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond, zone_bit};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILL: u16 = 1;
const ROCK: u16 = 2;
const SPIRE: u16 = 3; // artifact with Ascend (static_cond::TEN_PERMANENTS)
const TETHER: u16 = 4; // artifact: activated ability grants WHILE_ON_BATTLEFIELD control of target creature
const SCOUT: u16 = 5; // 2/2 creature

const RT_TETHER: u16 = 100;

const DECK: [u16; 30] = [FILL; 30];

const ASCEND_STATICS: [Static; 1] = [Static {
    routine: 0,
    parts: 0,
    zones: zone_bit::BATTLEFIELD,
}];

// Zone bit 2 is the battlefield (exec::zone_code).
const TARGET_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

struct Book {
    tether_ops: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut tether_ops = [Instr::ZERO; 3];
        // dur::WHILE_ON_BATTLEFIELD == 3.
        assemble("ADD_EFFECT #0, r0, #3\nRET", &mut tether_ops).unwrap();
        Self { tether_ops }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        match card {
            ROCK | SPIRE | TETHER => Face {
                types: ARTIFACT,
                name: u32::from(card),
                ..Face::default()
            },
            SCOUT => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if face == 0 && card == SPIRE {
            &ASCEND_STATICS
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == RT_TETHER && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::default(),
        })
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (face == 0 && card == TETHER && i == 0).then_some(Ability {
            effect: Spell {
                timing: Timing::Instant,
                targets: &TARGET_CREATURE,
                ops: &self.tether_ops,
                regs: 1,
                routine: RT_TETHER,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == RT_TETHER)
            .then(|| self.ability(TETHER, 0, 0))
            .flatten()
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if face == 0 && card == SPIRE && i == 0 {
            static_cond::TEN_PERMANENTS
        } else {
            static_cond::NONE
        }
    }

    fn has_ascend(&self) -> bool {
        true
    }
}

#[derive(Default)]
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: NoLog,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new();
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut log = NoLog;
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, book, log }
    }

    fn free_slot(&self, skip: usize) -> u16 {
        (0..self.g.slots.len())
            .filter(|&i| zone::bit(&self.g.free, i))
            .nth(skip)
            .expect("free slot") as u16
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.free_slot(0);
        let to = pack_dest(zone::battlefield(4), Pos::Top);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, u32::from(slot), to, Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn emit_one(&mut self, ev: Event) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let b = cx.batch().unwrap();
        cx.emit_with(&Event { batch: b, ..ev }, &[]).unwrap();
    }

    fn act_batch(&mut self, rows: &[Event]) {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        act::act::<J, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env.derive,
            rows,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act must not allocate");
    }

    fn holds_blessing(&self, seat: usize) -> bool {
        self.g.seats[seat].designations & (1 << designation::CITYS_BLESSING) != 0
    }

    fn controller_of(&mut self, slot: u16) -> u8 {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &self.book, &mut *self.x).unwrap();
        assert_eq!(armed.disarm(), 0, "chars::pull must not allocate");
        let v = self.d.view();
        chars::get(&v, usize::from(slot))
            .expect("live slot")
            .controller()
    }

    fn legal(&self, dec: &Decision) -> &[u32] {
        &self.x.legal[..usize::from(dec.count)]
    }

    fn step_armed(&mut self) -> Decision {
        let armed = gx_alloc::check::arm();
        let o = step::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &self.book, &mut *self.x),
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "step must not allocate");
        match o {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_armed(&mut self, dec: &Decision, choice: u16) -> Decision {
        let armed = gx_alloc::check::arm();
        let o = apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &self.book, &mut *self.x),
            dec.tag,
            choice,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "apply must not allocate");
        match o {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn drive_to_seat1_main1(&mut self) -> Decision {
        let mut dec = self.step_armed();
        for _ in 0..2000 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 1
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return dec;
            }
            dec = self.apply_armed(&dec, 0);
        }
        panic!("never reached seat 1 priority in seat 0 main1");
    }

    fn activate_tether(&mut self, dec: Decision, tether: ObjRef) -> Decision {
        let want = code(
            class::ACTIVATE,
            gx_core::control::activate::operand(tether.slot, 0),
        );
        let idx = self
            .legal(&dec)
            .iter()
            .position(|&c| c == want)
            .expect("activate tether in legal list") as u16;
        let dec = self.apply_armed(&dec, idx);
        assert_eq!(dec.kind, DecisionKind::Choose, "choose target creature");
        let mut dec = self.apply_armed(&dec, 0);
        for _ in 0..4 {
            assert_eq!(dec.kind, DecisionKind::Priority);
            dec = self.apply_armed(&dec, 0);
        }
        assert_eq!(dec.kind, DecisionKind::Priority);
        dec
    }
}

/// Seat 1 controls SPIRE (Ascend) + 6 ROCKs + TETHER (S) with a
/// `WHILE_ON_BATTLEFIELD` Layer-2 control record on seat 2's SCOUT (X):
/// 7 + S + X = 9 permanents.
fn setup_stolen(seed: u64, with_spire: bool, rocks: usize) -> (World, Decision, ObjRef, ObjRef) {
    let mut w = World::new(seed);
    if with_spire {
        w.put_bf(SPIRE, 1);
    }
    for _ in 0..rocks {
        w.put_bf(ROCK, 1);
    }
    let s = w.put_bf(TETHER, 1);
    let x = w.put_bf(SCOUT, 2);
    let dec = w.drive_to_seat1_main1();
    let dec = w.activate_tether(dec, s);
    assert_eq!(w.controller_of(x.slot), 1, "seat 1 controls X via S");
    assert!(!w.holds_blessing(1), "no blessing before the batch");
    (w, dec, s, x)
}

/// CR 702.131b, 702.131c, 611.2b (#1268 finding 3):
/// Seat 1 controls 7 + S + X = 9 permanents, where S's `WHILE_ON_BATTLEFIELD`
/// record gives seat 1 control of seat 2's X. In one batch, S moves to the
/// graveyard while two permanents enter under seat 1 (truly 7 + 2 = 9, never
/// ten). Seat 1 must NOT gain the city's blessing and X returns to seat 2.
/// Control case: with S staying and the same two permanents entering, seat 1
/// DOES gain the city's blessing.
#[test]
fn ascend_does_not_count_a_control_effect_whose_source_left_in_the_same_batch() {
    let (mut w, dec, s, x) = setup_stolen(1, true, 6);
    let slot_a = w.free_slot(0);
    let slot_b = w.free_slot(1);
    let bf = pack_dest(zone::battlefield(4), Pos::Top);
    let gy = pack_dest(zone::graveyard(1), Pos::Top);
    let batch = [
        Event::zone_move(0, s.to_u32(), gy, Cause::Destroy),
        Event::zone_move(0, u32::from(slot_a), bf, Cause::Create)
            .with_b(u32::from(ROCK) | (1u32 << 24)),
        Event::zone_move(0, u32::from(slot_b), bf, Cause::Create)
            .with_b(u32::from(ROCK) | (1u32 << 24)),
    ];
    w.act_batch(&batch);
    let dec = w.apply_armed(&dec, 0);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert!(
        !w.holds_blessing(1),
        "seat 1 truly had 9 permanents, never 10: lapsed control effect must not grant blessing"
    );
    assert_eq!(
        w.controller_of(x.slot),
        2,
        "Chars controller of X must return to seat 2 once S has left"
    );

    // Control case: S stays and the same two permanents enter under seat 1.
    let (mut ctrl, dec, _s, x) = setup_stolen(2, true, 6);
    let slot_a = ctrl.free_slot(0);
    let slot_b = ctrl.free_slot(1);
    let enter_two = [
        Event::zone_move(0, u32::from(slot_a), bf, Cause::Create)
            .with_b(u32::from(ROCK) | (1u32 << 24)),
        Event::zone_move(0, u32::from(slot_b), bf, Cause::Create)
            .with_b(u32::from(ROCK) | (1u32 << 24)),
    ];
    ctrl.act_batch(&enter_two);
    let dec = ctrl.apply_armed(&dec, 0);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert!(
        ctrl.holds_blessing(1),
        "with S staying, seat 1 controls >= 10 permanents (X included) and gets the blessing"
    );
    assert_eq!(ctrl.controller_of(x.slot), 1, "seat 1 still controls X");
}

/// CR 702.131b, 800.4a (#1268 finding 3): `before_priority` runs `leave_rest`
/// before `ascend::hook`, so an uncleaned departing seat's owned permanent
/// controlled by seat 1 is not counted as seat 1's tenth permanent.
#[test]
fn ascend_waits_for_a_departures_rest_before_counting() {
    let (mut w, _dec, _s, x) = setup_stolen(3, false, 7);
    // Seat 1 now has 7 ROCKs + TETHER + SPIRE = 9 own permanents, plus seat 2's X = 10.
    w.put_bf(SPIRE, 1);
    w.emit_one(Event::new(K::SeatLeaves, 0).with_b(1 << 2));
    w.emit_one(Event::new(K::TailOwed, 0).with_b(1));
    w.g.control.flags &= !DECISION_PENDING;

    let armed = gx_alloc::check::arm();
    for _ in 0..8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        if priority::before_priority(&mut cx).unwrap().is_none() {
            break;
        }
    }
    assert_eq!(armed.disarm(), 0, "before_priority must not allocate");
    assert!(
        !w.holds_blessing(1),
        "departed seat 2's uncleaned permanent X must not grant seat 1 the blessing"
    );
    assert_eq!(
        w.g.slots[usize::from(x.slot)].zone,
        zone::NONE,
        "leave_rest must have ceased seat 2's owned permanent X"
    );
}
