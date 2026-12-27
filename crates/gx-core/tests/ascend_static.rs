//! Ascend on a permanent (CR 702.131b, 702.131c, 702.131d; issue #1075).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::filter::{Atom, Clause, Filter as ProgFilter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Timing, Trigger, this};
use gx_state::event::{Event, EventKind as K, designation};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond, zone_bit,
};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILL: u16 = 1;
const ROCK: u16 = 2;
const SPIRE: u16 = 3; // artifact with Ascend (static_cond::TEN_PERMANENTS)
const ANTHEM: u16 = 4; // enchantment: while city's blessing, your creatures get +1/+1
const WATCHER: u16 = 5; // enchantment: whenever a creature with power >= 3 enters, gain 5 life
const SCOUT: u16 = 6; // {0} 2/2 creature; when this enters, gain 1 life
const VANILLA: u16 = 7; // {0} 2/2 creature, no triggers
const STEAL_AURA: u16 = 8; // enchantment: layer-2 control of attached permanent
const TELLER: u16 = 9; // enchantment with storied (TEN_PERMANENTS naming the story)
const RELIC: u16 = 10; // legendary artifact
const TALE_ANTHEM: u16 = 11; // enchantment: while you have an enduring story, +1/+1
const NO_TALE_ANTHEM: u16 = 12; // enchantment: unless you have an enduring story, +1/+1

const RT_ANTHEM: u16 = 100;
const RT_STEAL: u16 = 101;
const RT_WATCHER: u16 = 200;
const RT_SCOUT_ETB: u16 = 201;

const DECK: [u16; 30] = [FILL; 30];

const ASCEND_STATICS: [Static; 1] = [Static {
    routine: 0,
    parts: 0,
    zones: zone_bit::BATTLEFIELD,
}];

const ANTHEM_STATICS: [Static; 1] = [Static {
    routine: RT_ANTHEM,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

const STEAL_STATICS: [Static; 1] = [Static {
    routine: RT_STEAL,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

fn power_at_least_3() -> ProgFilter {
    let mut f = ProgFilter::ANY;
    let mut c = Clause::default();
    let ty_mask = u128::from(CREATURE) << gx_prog::filter::sig::TYPES;
    c.mask = ty_mask;
    c.want = ty_mask;
    f.n = 1;
    f.clauses[0] = c;
    f.atoms_n = 1;
    f.atoms[0] = Atom {
        clauses: 1,
        kind: atom::POWER,
        cmp: cmp::GE,
        value: 3,
    };
    f.with_reads()
}

struct Book {
    ret: [Instr; 2],
    gain1: [Instr; 3],
    gain5: [Instr; 3],
    has_ascend: bool,
    pow3: ProgFilter,
}

impl Book {
    fn new(has_ascend: bool) -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut gain1 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let mut gain5 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut gain5).unwrap();
        Self {
            ret,
            gain1,
            gain5,
            has_ascend,
            pow3: power_at_least_3(),
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        match card {
            ROCK | SPIRE => Face {
                types: ARTIFACT,
                name: u32::from(card),
                ..Face::default()
            },
            RELIC => Face {
                types: ARTIFACT,
                supertypes: gx_view::sba_cand::ty::LEGENDARY,
                name: u32::from(card),
                ..Face::default()
            },
            ANTHEM | WATCHER | STEAL_AURA | TELLER | TALE_ANTHEM | NO_TALE_ANTHEM => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            SCOUT | VANILLA => Face {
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
        if face != 0 {
            return &[];
        }
        match card {
            SPIRE if self.has_ascend => &ASCEND_STATICS,
            TELLER => &ASCEND_STATICS,
            ANTHEM | TALE_ANTHEM | NO_TALE_ANTHEM => &ANTHEM_STATICS,
            STEAL_AURA => &STEAL_STATICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        match routine {
            RT_ANTHEM => Some(Part {
                ext: 0,
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: 1,
                t: 1,
                from_regs: false,
                cda: false,
                filter: Filter {
                    types_any: CREATURE,
                    ctl: Rel::You,
                    ..Filter::default()
                },
            }),
            RT_STEAL => Some(Part {
                ext: 0,
                layer: layer::L2,
                op: Op::Control,
                arg: Part::EFFECT_CONTROLLER,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    attached: true,
                    ..Filter::default()
                },
            }),
            _ => None,
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if face != 0 {
            return None;
        }
        match card {
            SCOUT | VANILLA => Some(Spell {
                ops: &self.ret,
                regs: 1,
                routine: card,
                timing: Timing::Sorcery,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        if face != 0 || i != 0 {
            return None;
        }
        match card {
            WATCHER => Some(Trigger {
                on: On::Enter,
                seat: gx_prog::spell::seat::ANY,
                this: this::ANY,
                filter: self.pow3,
                effect: Spell {
                    ops: &self.gain5,
                    regs: 1,
                    routine: RT_WATCHER,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
            }),
            SCOUT => Some(Trigger {
                on: On::Enter,
                seat: gx_prog::spell::seat::ANY,
                this: this::SOURCE,
                filter: ProgFilter::ANY,
                effect: Spell {
                    ops: &self.gain1,
                    regs: 1,
                    routine: RT_SCOUT_ETB,
                    timing: Timing::Instant,
                    ..Spell::EMPTY
                },
            }),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_WATCHER => self.trigger(WATCHER, 0, 0),
            RT_SCOUT_ETB => self.trigger(SCOUT, 0, 0),
            _ => None,
        }
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if face != 0 || i != 0 {
            return static_cond::NONE;
        }
        match card {
            SPIRE if self.has_ascend => static_cond::TEN_PERMANENTS,
            ANTHEM => static_cond::CITYS_BLESSING,
            TELLER => static_cond::TEN_PERMANENTS,
            TALE_ANTHEM | NO_TALE_ANTHEM => static_cond::HAS_DESIGNATION,
            _ => static_cond::NONE,
        }
    }

    fn has_dynamic_static_conds(&self) -> bool {
        true
    }

    fn static_cond_arg(&self, card: u16, _: u8, _: u8) -> (u16, u8) {
        let story = u16::from(designation::ENDURING_STORY);
        match card {
            TELLER | TALE_ANTHEM => (story, 0),
            NO_TALE_ANTHEM => (story, static_cond::NOT),
            _ => (0, 0),
        }
    }

    fn has_ascend(&self) -> bool {
        self.has_ascend
    }
}

/// Counts `Designate` events emitted for `CITYS_BLESSING` per seat.
#[derive(Default)]
struct BlessingLog([u32; 4]);

impl FullLog for BlessingLog {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::Designate)
            && (ev.c() & 0xff) as u8 == designation::CITYS_BLESSING
            && let Some(c) = self.0.get_mut(usize::from(ev.seat()))
        {
            *c += 1;
        }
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: BlessingLog,
}

impl World {
    fn new(seed: u64, has_ascend: bool) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new(has_ascend);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut log = BlessingLog::default();
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx =
                Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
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

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put_zone(card, owner, zone::battlefield(4))
    }

    fn put_hand(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put_zone(card, owner, zone::hand(usize::from(owner)))
    }

    fn put_zone(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn destroy(&mut self, obj: ObjRef, owner: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        let ev = Event::zone_move(b, obj.to_u32(), to, Cause::Destroy);
        cx.emit_with(&ev, &[]).unwrap();
    }

    fn phase(&mut self, obj: ObjRef, out: bool) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        let b = cx.batch().unwrap();
        let k = if out { K::PhaseOut } else { K::PhaseIn };
        cx.emit_with(&Event::new(k, b).with_a(obj.to_u32()), &[])
            .unwrap();
    }

    fn holds_blessing(&self, seat: usize) -> bool {
        self.g.seats[seat].designations & (1 << designation::CITYS_BLESSING) != 0
    }

    fn holds_story(&self, seat: usize) -> bool {
        self.g.seats[seat].designations & (1 << designation::ENDURING_STORY) != 0
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &self.book, &mut *self.x).unwrap();
        assert_eq!(armed.disarm(), 0);
        let v = self.d.view();
        let ch = chars::get(&v, slot).expect("live slot");
        (ch.power, ch.toughness)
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

    fn drive_to_main1(&mut self) -> Decision {
        let mut dec = self.step_armed();
        for _ in 0..2000 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return dec;
            }
            dec = self.apply_armed(&dec, 0);
        }
        panic!("never reached seat 0 main1");
    }

    fn cast_from_hand(&mut self, dec: Decision, obj: ObjRef) -> Decision {
        let want = code(class::CAST, gx_core::control::cast::operand(obj.slot, 0, 0));
        let idx = self
            .legal(&dec)
            .iter()
            .position(|&c| c == want)
            .expect("cast code in legal list") as u16;
        self.apply_armed(&dec, idx)
    }

    fn pass_round(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..4 {
            assert_eq!(dec.kind, DecisionKind::Priority);
            dec = self.apply_armed(&dec, 0);
        }
        dec
    }
}

/// (a) & (b): 9 permanents (Ascend + 8 others) -> no blessing; 10th entering
/// grants the blessing before priority (702.131b); dropping back to 9 keeps it
/// (702.131c) and returning to 10 does not emit a second Designate.
#[test]
fn ascend_permanent_grants_at_ten_and_keeps_at_nine() {
    let mut w = World::new(1, true);
    w.put_bf(SPIRE, 0);
    let mut rocks = Vec::new();
    for _ in 0..8 {
        rocks.push(w.put_bf(ROCK, 0));
    }
    // Mark one rock as a token: tokens are permanents and count toward ten.
    w.g.slots[usize::from(rocks[0].slot)].status |= status::TOKEN;
    let tenth = w.put_hand(VANILLA, 0);

    let mut dec = w.drive_to_main1();
    assert!(!w.holds_blessing(0), "9 permanents must not grant blessing");
    assert_eq!(w.log.0[0], 0);

    // Cast the 10th permanent and let it resolve.
    dec = w.cast_from_hand(dec, tenth);
    dec = w.pass_round(dec);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert!(
        w.holds_blessing(0),
        "10th permanent entering must grant blessing before priority (CR 702.131b)"
    );
    assert_eq!(w.log.0[0], 1, "exactly one Designate emitted");

    // (b) Destroy one permanent (count drops to 9): blessing is kept (702.131c).
    w.destroy(rocks[1], 0);
    dec = w.apply_armed(&dec, 0);
    assert!(w.holds_blessing(0), "blessing stays when count drops to 9");

    // Return to 10 permanents: must not emit a second Designate.
    w.put_bf(ROCK, 0);
    let _ = w.apply_armed(&dec, 0);
    assert!(w.holds_blessing(0));
    assert_eq!(w.log.0[0], 1, "must not get the blessing a second time");
}

/// (c): seat 0 with 9 permanents + Ascend gets nothing; seat 1 with 10 + Ascend
/// gets the blessing; seat 2 with 10 and no Ascend gets nothing.
#[test]
fn ascend_applies_only_to_qualifying_seat() {
    let mut w = World::new(2, true);
    // Seat 0: 9 permanents (Ascend + 8 rocks).
    w.put_bf(SPIRE, 0);
    for _ in 0..8 {
        w.put_bf(ROCK, 0);
    }
    // Seat 1: 10 permanents (Ascend + 9 rocks).
    w.put_bf(SPIRE, 1);
    for _ in 0..9 {
        w.put_bf(ROCK, 1);
    }
    // Seat 2: 10 permanents, no Ascend permanent.
    for _ in 0..10 {
        w.put_bf(ROCK, 2);
    }

    let _dec = w.drive_to_main1();
    assert!(!w.holds_blessing(0), "seat 0 has only 9 permanents");
    assert!(w.holds_blessing(1), "seat 1 has 10 permanents and Ascend");
    assert!(!w.holds_blessing(2), "seat 2 has no Ascend permanent");
    assert!(!w.holds_blessing(3), "seat 3 has 0 permanents");
}

/// (d): phased-out permanents do not count toward ten, and a phased-out Ascend
/// permanent does not grant the blessing (CR 702.26b, 702.131b).
#[test]
fn phased_out_permanents_do_not_count_for_ascend() {
    let mut w = World::new(3, true);
    let dec = w.drive_to_main1();
    let spire = w.put_bf(SPIRE, 0);
    let mut rocks = Vec::new();
    for _ in 0..9 {
        rocks.push(w.put_bf(ROCK, 0));
    }
    // Phase out one rock -> 9 phased-in permanents.
    w.phase(rocks[0], true);
    let dec = w.apply_armed(&dec, 0);
    assert!(
        !w.holds_blessing(0),
        "phased-out permanent must not count toward ten"
    );

    // Phase the rock back in, but phase out the Ascend permanent itself -> still no blessing.
    w.phase(rocks[0], false);
    w.phase(spire, true);
    let dec = w.apply_armed(&dec, 0);
    assert!(
        !w.holds_blessing(0),
        "phased-out Ascend permanent must not grant blessing"
    );

    // Phase the Ascend permanent back in -> 10 phased-in permanents -> blessing gained.
    w.phase(spire, false);
    let _dec = w.apply_armed(&dec, 0);
    assert!(
        w.holds_blessing(0),
        "phasing back in to 10 permanents must grant blessing"
    );
}

/// (e): CR 702.131d: a blessing-gated anthem applies before enters triggers of
/// the tenth permanent check, so both the trigger's filter (`power >= 3`) and
/// the source stats at the moment triggers are put on the stack see the anthem.
#[test]
fn blessing_anthem_applies_before_tenth_permanent_triggers_check() {
    // Negative control: 8 permanents on board, 9th entering does not trigger watcher.
    let mut ctrl = World::new(4, true);
    ctrl.put_bf(SPIRE, 0);
    ctrl.put_bf(ANTHEM, 0);
    ctrl.put_bf(WATCHER, 0);
    for _ in 0..5 {
        ctrl.put_bf(ROCK, 0);
    }
    let scout9 = ctrl.put_hand(SCOUT, 0);
    let mut dec = ctrl.drive_to_main1();
    dec = ctrl.cast_from_hand(dec, scout9);
    dec = ctrl.pass_round(dec);
    assert!(!ctrl.holds_blessing(0));
    assert_eq!(ctrl.pt(usize::from(scout9.slot)), (2, 2));
    // Only SCOUT's own trigger goes on the stack (no TriggerOrder decision).
    assert_eq!(dec.kind, DecisionKind::Priority);
    dec = ctrl.pass_round(dec);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert_eq!(ctrl.life(0), 41, "only scout's +1 life trigger resolved");

    // Positive test: 9 permanents on board, 2/2 SCOUT entering as 10th permanent.
    let mut w = World::new(4, true);
    w.put_bf(SPIRE, 0);
    w.put_bf(ANTHEM, 0);
    w.put_bf(WATCHER, 0);
    for _ in 0..6 {
        w.put_bf(ROCK, 0);
    }
    let scout10 = w.put_hand(SCOUT, 0);
    let mut dec = w.drive_to_main1();
    assert!(!w.holds_blessing(0), "no blessing at 9 permanents");

    dec = w.cast_from_hand(dec, scout10);
    dec = w.pass_round(dec);

    // At the moment the enters triggers are being put on the stack:
    // seat 0 holds the blessing, SCOUT is already 3/3 (anthem reapplied), and
    // BOTH SCOUT's trigger and WATCHER's `power >= 3` trigger fired (count == 2).
    assert!(
        w.holds_blessing(0),
        "seat 0 must hold blessing before triggers go on the stack"
    );
    assert_eq!(
        w.pt(usize::from(scout10.slot)),
        (3, 3),
        "blessing-gated anthem must already apply to the 10th permanent (CR 702.131d)"
    );
    assert_eq!(
        dec.kind,
        DecisionKind::TriggerOrder,
        "both SCOUT and WATCHER (power >= 3) must have triggered"
    );
    assert_eq!(dec.count, 2, "two enters triggers pending");

    // Order the triggers and resolve both -> +5 + 1 = 46 life.
    dec = w.apply_armed(&dec, 0);
    dec = w.pass_round(dec);
    dec = w.pass_round(dec);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert_eq!(w.life(0), 46, "watcher (+5) and scout (+1) both resolved");
}

/// (f): with no Ascend permanent anywhere (`has_ascend() == false`), the check
/// does nothing and allocates nothing.
#[test]
fn no_ascend_permanent_does_nothing_and_allocates_nothing() {
    let mut w = World::new(5, false);
    for _ in 0..12 {
        w.put_bf(ROCK, 0);
    }
    let dec = w.drive_to_main1();
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert!(
        !w.holds_blessing(0),
        "no Ascend permanent means no blessing"
    );
    assert_eq!(w.log.0[0], 0);
}

/// Face-down Ascend permanent counts toward ten but does not provide Ascend
/// (CR 708.2a), while a permanent stolen via a layer-2 control effect counts
/// toward its new controller's ten permanents (CR 613.1b, 702.131b).
#[test]
fn face_down_ascend_inert_and_layer2_control_counts() {
    let mut w = World::new(6, true);
    let dec = w.drive_to_main1();
    // Seat 0: face-down SPIRE + 9 rocks = 10 permanents, but no face-up Ascend.
    let spire_fd = w.put_bf(SPIRE, 0);
    w.g.slots[usize::from(spire_fd.slot)].status |= status::FACE_DOWN;
    for _ in 0..9 {
        w.put_bf(ROCK, 0);
    }
    let dec = w.apply_armed(&dec, 0);
    assert!(
        !w.holds_blessing(0),
        "face-down Ascend permanent has no printed abilities (CR 708.2a)"
    );

    // Seat 1: face-up SPIRE + 7 rocks + STEAL_AURA (9 permanents), stealing
    // one of seat 2's rocks in layer 2 -> 10 permanents controlled by seat 1.
    w.put_bf(SPIRE, 1);
    for _ in 0..7 {
        w.put_bf(ROCK, 1);
    }
    let aura = w.put_bf(STEAL_AURA, 1);
    let victim = w.put_bf(ROCK, 2);
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::new(K::Attach, b)
            .with_a(aura.to_u32())
            .with_b(victim.to_u32());
        cx.emit_with(&ev, &[]).unwrap();
    }
    let _dec = w.apply_armed(&dec, 0);
    assert!(
        w.holds_blessing(1),
        "layer-2 controlled permanent counts as seat 1's tenth permanent (CR 613.1b)"
    );
}

/// CR 702.195a, 702.195b: a permanent that is both legendary and an artifact counts once; the
/// third counted permanent gives the story, which stays, and only to its controller. Ascend's
/// count of ten is not met, so nobody has the blessing.
#[test]
fn storied_grants_at_three_counted_once_each_and_keeps() {
    let mut w = World::new(6, true);
    w.put_bf(TELLER, 0);
    let relic = w.put_bf(RELIC, 0);
    w.put_bf(ROCK, 0);
    w.put_bf(VANILLA, 0);
    for _ in 0..3 {
        w.put_bf(ROCK, 1);
    }
    let dec = w.drive_to_main1();
    assert!(!w.holds_story(0), "a legendary artifact counts once");
    assert!(!w.holds_story(1), "seat 1 controls no permanent with storied");

    let third = w.put_bf(ROCK, 0);
    let dec = w.apply_armed(&dec, 0);
    assert!(w.holds_story(0), "three give the story");
    assert!(!w.holds_blessing(0));

    w.destroy(relic, 0);
    w.destroy(third, 0);
    w.apply_armed(&dec, 0);
    assert!(w.holds_story(0), "the story stays");
    assert!(!w.holds_story(1));
}

/// CR 702.195b, 611.3a: a static that asks for the story of its own controller starts to apply
/// as that player gets it, and one that asks for its absence stops.
#[test]
fn a_story_gated_static_reads_its_own_controllers_story() {
    let mut w = World::new(7, true);
    w.put_bf(TELLER, 0);
    w.put_bf(TALE_ANTHEM, 0);
    let bear = w.put_bf(VANILLA, 0);
    w.put_bf(TALE_ANTHEM, 1);
    w.put_bf(NO_TALE_ANTHEM, 1);
    let other = w.put_bf(VANILLA, 1);
    w.put_bf(ROCK, 0);
    let dec = w.drive_to_main1();
    assert_eq!(w.pt(usize::from(bear.slot)), (2, 2));
    assert_eq!(w.pt(usize::from(other.slot)), (3, 3), "no story: one of two");

    w.put_bf(NO_TALE_ANTHEM, 0);
    assert_eq!(w.pt(usize::from(bear.slot)), (3, 3), "unless you have it");
    w.put_bf(ROCK, 0);
    w.put_bf(RELIC, 0);
    w.apply_armed(&dec, 0);
    assert!(w.holds_story(0));
    assert_eq!(w.pt(usize::from(bear.slot)), (3, 3), "one ends as one starts");
    assert_eq!(w.pt(usize::from(other.slot)), (3, 3), "seat 1 has no story");
}
