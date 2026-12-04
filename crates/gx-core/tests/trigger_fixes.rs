//! Review fixes in the observe step, trigger records and placement
//! (docs/hld/08-triggers.md; REVIEW-main F7, F14, F15, F20, F22; AUDIT
//! W4B-10). Every engine call is armed and allocates nothing.

gx_alloc::install!();

use core::mem::offset_of;
use gx_core::act;
use gx_core::control::{self, Ctx, Env, StoreRng};
use gx_core::trigger::{self, Match};
use gx_state::event::{Event, EventKind as K, SEAT_NONE};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{PullCx, ViewId};
use gx_view::trig_index::{condition, stub};

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::CREATURE;
/// The card a layer-2 effect hands to seat 1 (D12, CR 613.1b).
const STOLEN: u16 = 0x0100;
const TO_SEAT_1: [Static; 1] = [Static {
    routine: 101,
    parts: 1,
    zones: 0,
}];

/// Every card is a 3/3 creature but the state watcher; `STOLEN` and
/// `stub::DEATH_WATCH` under `steal` are controlled by seat 1 in layer 2.
struct Prog {
    steal: bool,
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == stub::NO_CREATURES {
            return Face::default();
        }
        Face {
            types: CREATURE,
            power: 3,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            STOLEN => &TO_SEAT_1,
            stub::DEATH_WATCH if self.steal => &TO_SEAT_1,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 101 && i == 0).then_some(Part {
            layer: layer::L2,
            op: Op::Control,
            arg: 1,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

const PROG: Prog = Prog { steal: false };
const STEAL: Prog = Prog { steal: true };

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    p: &'static Prog,
}

fn world(p: &'static Prog) -> World {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    for s in 0..4 {
        g.seats[s].life = 20;
    }
    World {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        p,
    }
}

impl World {
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }
    fn act(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(self.p, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
    }
    fn used(&self) -> Vec<usize> {
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .collect()
    }
    /// The trigger hook, then `step` until the next decision or the end.
    fn place(&mut self) {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, self.p, &mut *self.x);
        {
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut log,
                &mut env,
            );
            control::trigger::hook(&mut cx).unwrap();
        }
        let _ = control::step::<NoJournal, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
        );
    }
    fn stack(&self) -> &[u16] {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        )
    }
    fn top(&self) -> ObjRef {
        let s = self.stack()[0];
        ObjRef {
            slot: s,
            incarnation: self.g.slots[s as usize].incarnation,
        }
    }
    fn leave(&mut self, seat: u8) {
        self.g.header.seat_fields[offset_of!(SeatHeader, left)] |= 1 << seat;
    }
}

fn destroy(obj: ObjRef, owner: u8) -> Event {
    Event::zone_move(
        0,
        obj.to_u32(),
        pack_dest(zone::graveyard(owner as usize), Pos::Top),
        Cause::Destroy,
    )
}

/// F14: a pending row's amount is the damage (`c`) of a `DamageDealt` and
/// the count (`c >> 8`) of an `AddCounters` (03 catalogue), not `b`.
#[test]
fn trigger_record_reads_the_amount_operand() {
    let e = TrigEntry::ZERO;
    let x = Match::default();
    let dmg = Event::new(K::DamageDealt, 0).with_a(7).with_b(1).with_c(5);
    let ctr = Event::new(K::AddCounters, 0).with_a(7).with_c(3 | 4 << 8);
    let gain = Event::new(K::GainLife, 0).with_seat(0).with_b(6);
    let armed = gx_alloc::check::arm();
    let (a, b, c) = (
        trigger::record(&e, &dmg, 0, &x, SEAT_NONE).amount,
        trigger::record(&e, &ctr, 0, &x, SEAT_NONE).amount,
        trigger::record(&e, &gain, 0, &x, SEAT_NONE).amount,
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!((a, b, c), (5, 4, 6));
}

/// F14, CR 603.10a, D17: the subject's LKI keeps its controller before the
/// move (seat 1, by a layer-2 effect), not the owner the move reset it to.
#[test]
fn trigger_lki_keeps_the_controller_before_the_move() {
    let mut w = world(&PROG);
    w.create(0, stub::DEATH_WATCH);
    let stolen = w.create(0, STOLEN);
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(stolen, 0)]);
    assert_eq!(armed.disarm(), 0);
    let row = w.used()[0];
    let lki = w.g.lki[w.g.pending[row].subject_lki as usize];
    assert_eq!(lki.owner(), 0);
    assert_eq!(
        lki.controller(),
        1,
        "controller as it last existed (608.2h)"
    );
}

/// F7, CR 603.3a, D12: a trigger's controller is its source's layer-2
/// controller.
#[test]
fn trigger_controller_is_the_layer_2_controller() {
    let mut w = world(&STEAL);
    w.create(0, stub::DEATH_WATCH);
    let v = w.create(2, stub::VANILLA);
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(v, 2)]);
    assert_eq!(armed.disarm(), 0);
    let row = w.used()[0];
    assert_eq!(w.g.pending[row].controller, 1);
}

/// F15, CR 702.26b: a phased-out creature is treated as though it does not
/// exist, so "you control no creatures" holds.
#[test]
fn trigger_no_creatures_skips_phased_out() {
    let mut w = world(&PROG);
    let c = w.create(0, stub::VANILLA);
    // `PhaseOut` has no fold yet: the status bit, then a full rebuild.
    w.g.slots[c.slot as usize].status |= zone::status::PHASED_OUT;
    *w.d = Dv::ZERO;
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let armed = gx_alloc::check::arm();
    pcx.pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
    let holds = trigger::condition_holds(&*w.g, &*w.d, condition::NO_CREATURES, 0);
    assert_eq!(armed.disarm(), 0);
    assert!(holds);
}

/// F15, CR 800.4a: "each opponent loses 1 life" skips a seat that left.
#[test]
fn trigger_drain_skips_departed_seats() {
    let mut w = world(&PROG);
    w.create(0, stub::DEATH_WATCH);
    let v = w.create(1, stub::VANILLA);
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(v, 1)]);
    w.place();
    w.leave(2);
    let top = w.top();
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let r = trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, top);
    assert_eq!(armed.disarm(), 0);
    assert!(r.is_ok(), "{r:?}");
    let life: Vec<i32> = w.g.seats[..4].iter().map(|s| s.life).collect();
    assert_eq!(life, vec![20, 19, 20, 19]);
}

/// F22, CR 800.4a: a pending trigger of a seat that left is dropped, never
/// put on the stack; the others are placed.
#[test]
fn trigger_departed_seats_rows_are_dropped() {
    let mut w = world(&PROG);
    w.create(0, stub::DEATH_WATCH);
    w.create(1, stub::DEATH_WATCH);
    let v = w.create(3, stub::VANILLA);
    w.act(&[destroy(v, 3)]);
    assert_eq!(w.used().len(), 2);
    w.leave(1);
    let armed = gx_alloc::check::arm();
    w.place();
    assert_eq!(armed.disarm(), 0);
    assert!(w.used().is_empty(), "nothing left pending");
    let s = w.stack();
    assert_eq!(s.len(), 1, "only seat 0's trigger is placed");
    assert_eq!(w.g.slots[s[0] as usize].controller(), 0);
}

/// F20 (first half), 08 "Lifetimes": a state trigger's record is freed
/// once it leaves the stack, so the record pool does not fill.
#[test]
fn trigger_state_record_is_freed_after_it_resolves() {
    let mut w = world(&PROG);
    w.create(0, stub::NO_CREATURES);
    let armed = gx_alloc::check::arm();
    w.place();
    assert_eq!(w.stack().len(), 1);
    assert_eq!(w.g.trig_free[0] & 1, 0, "the record is held on the stack");
    let top = w.top();
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let _ = trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, top);
    assert_eq!(armed.disarm(), 0);
    assert!(w.stack().is_empty());
    assert_ne!(w.g.trig_free[0] & 1, 0, "the record is free again");
}

/// F24, 08 "Lifetimes" (CR 400.7, 603.8): a state trigger's record is freed
/// when its source leaves, in the source's `ZoneMove` fold, though its
/// ability is still on the stack; the ability then resolves with no record
/// to clear. Failed before: the row stayed held until the pool stalled.
#[test]
fn trigger_state_record_is_freed_when_its_source_leaves() {
    let mut w = world(&PROG);
    let src = w.create(0, stub::NO_CREATURES);
    w.place();
    assert_eq!(w.stack().len(), 1);
    assert_eq!(w.g.trig_free[0] & 1, 0, "the record is held on the stack");
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(src, 0)]);
    assert_ne!(w.g.trig_free[0] & 1, 0, "the record left with its source");
    assert_eq!(
        w.g.trig_records[0],
        gx_state::store::d08_triggers::TrigMark::ZERO
    );
    let top = w.top();
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let _ = trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, top);
    assert_eq!(armed.disarm(), 0);
    assert!(w.stack().is_empty());
    assert_ne!(w.g.trig_free[0] & 1, 0);
}

/// W4B-10, W4B-7 item 6: the `TriggerOrder` frame is its header: the
/// pending area is canonical (D1) and nothing is kept in the frame.
#[test]
fn trigger_order_frame_is_its_header() {
    let s = n4::S;
    assert_eq!(
        control::frame_size(control::FrameKind::TriggerOrder, s, 0),
        FrameHeader::SIZE
    );
}

/// REVIEW-main F10 (CR 603.10a, 800.4a, D17): a look-back trigger whose
/// source ceases to exist in the same batch keeps the source's owner in its
/// LKI image. Phase 3 wipes a ceased slot before the image is taken, so the
/// owner is the one phase 2 recorded; before the fix it read seat 0.
#[test]
fn trigger_lki_of_a_ceased_source_keeps_its_owner() {
    let mut w = world(&PROG);
    let watcher = w.create(2, stub::DEATH_WATCH);
    let victim = w.create(2, 1);
    let cease = Event::zone_move(
        0,
        watcher.to_u32(),
        pack_dest(zone::NONE, Pos::Top),
        Cause::Cease,
    );
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(victim, 2), cease]);
    assert_eq!(armed.disarm(), 0);
    let row = w.used()[0];
    let p = w.g.pending[row];
    assert_ne!(
        p.source_lki,
        gx_state::event::emit::NO_LKI,
        "the source left: its LKI is kept"
    );
    let lki = w.g.lki[p.source_lki as usize];
    assert_eq!(lki.old, watcher.to_u32());
    assert_eq!(lki.owner(), 2, "the owner as the source last existed");
}

/// A program whose spell table, ability table and trigger table all answer
/// routine 0, with different register counts so a test can tell them apart.
struct Collide;

impl Program for Collide {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell_by_routine(&self, r: u16) -> Option<gx_prog::spell::Spell<'_>> {
        (r == 0).then_some(gx_prog::spell::Spell {
            regs: 1,
            ..gx_prog::spell::Spell::EMPTY
        })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<gx_prog::spell::Trigger<'_>> {
        (r == 0).then_some(gx_prog::spell::Trigger {
            on: gx_prog::spell::On::Draw,
            seat: gx_prog::spell::seat::ANY,
            this: gx_prog::spell::this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            effect: gx_prog::spell::Spell {
                regs: 3,
                ..gx_prog::spell::Spell::EMPTY
            },
        })
    }
}

/// REVIEW-main-c078104 F2 (CR 603.3, 608.2): a stub's triggered ability
/// (index 0 on its source) never resolves as the spell whose routine id is
/// 0; a compiled one (its `PROGRAM` bit) resolves with its row's effect;
/// a spell with its spell routine.
#[test]
fn a_stack_object_resolves_with_its_own_kinds_routine() {
    use gx_core::control::resolve::effect_of;
    use gx_state::event::push_ability::PROGRAM;
    use gx_state::store::d01_store_identity_zones::Slot;
    let stub = Slot {
        stack_source: 0x0001_0005,
        stack_ability: 0,
        ..Slot::ZERO
    };
    let compiled = Slot {
        cast_flags: PROGRAM,
        ..stub
    };
    let spell = Slot {
        stack_source: 0,
        ..stub
    };
    let armed = gx_alloc::check::arm();
    let r = [&stub, &compiled, &spell].map(|s| effect_of(&Collide, s).map(|x| x.regs));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, [None, Some(3), Some(1)]);
}

/// REVIEW-main-c078104 F14 (D17, CR 113.7a, 608.2h): a look-back trigger
/// whose token source ceased in the same batch is put on the stack, the
/// ability object taking the source's freed slot. The LKI rows stay held
/// by the stack object (not freed at the put), the ability resolves with
/// its source's definition read from the LKI (each opponent of seat 2
/// loses 1), and the rows are freed when it leaves the stack.
#[test]
fn trigger_lki_is_held_by_the_stack_object_until_it_leaves() {
    let mut w = world(&PROG);
    let watcher = w.create(2, stub::DEATH_WATCH);
    let victim = w.create(2, 1);
    let cease = Event::zone_move(
        0,
        watcher.to_u32(),
        pack_dest(zone::NONE, Pos::Top),
        Cause::Cease,
    );
    w.act(&[destroy(victim, 2), cease]);
    let p = w.g.pending[w.used()[0]];
    let armed = gx_alloc::check::arm();
    w.place();
    assert_eq!(w.stack().len(), 1);
    let top = w.top();
    for row in [p.source_lki, p.subject_lki] {
        assert_eq!(
            w.g.lki_free[row as usize / 32] & (1 << (row % 32)),
            0,
            "LKI row {row} is held while the ability is on the stack"
        );
    }
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let r = trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, top);
    assert_eq!(armed.disarm(), 0);
    assert!(r.is_ok(), "{r:?}");
    let life: Vec<i32> = w.g.seats[..4].iter().map(|s| s.life).collect();
    assert_eq!(
        life,
        vec![19, 19, 20, 19],
        "the source's definition, by LKI"
    );
    assert!(w.stack().is_empty());
    assert_eq!(
        w.g.lki_free,
        St::EMPTY.lki_free,
        "every LKI row is free again"
    );
}

/// REVIEW-main-c078104 F28: an event amount past `u16::MAX` saturates in the
/// pending row's `amount` (08-pending.toml, 2 bytes) rather than wrapping
/// to a small number (65,536 damage is not 0).
#[test]
fn trigger_record_amount_saturates() {
    let e = TrigEntry::ZERO;
    let x = Match::default();
    let dmg = Event::new(K::DamageDealt, 0).with_a(7).with_c(0x1_0000);
    let gain = Event::new(K::GainLife, 0).with_seat(0).with_b(70_000);
    let armed = gx_alloc::check::arm();
    let (a, b) = (
        trigger::record(&e, &dmg, 0, &x, SEAT_NONE).amount,
        trigger::record(&e, &gain, 0, &x, SEAT_NONE).amount,
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!((a, b), (u16::MAX, u16::MAX));
}

/// Counts `TriggerPend` events emitted while armed.
struct PendCount(u32);

impl gx_state::journal::FullLog for PendCount {
    fn append(&mut self, ev: &Event) {
        if ev.kind & 0x7f == K::TriggerPend as u8 {
            self.0 += 1;
        }
    }
    fn mark(&self) -> gx_state::journal::FullMark {
        gx_state::journal::FullMark::ZERO
    }
    fn check(&self, _: gx_state::journal::FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(
        &mut self,
        _: gx_state::journal::FullMark,
    ) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// CR 603.8, 707.10: a copy of a state trigger on the stack carries the
/// original's `stack_source` and `stack_ability` plus `status::COPY`. When
/// the copy leaves the stack, `PopStack` leaves the source's `on_stack` mark
/// set while the original is still on the stack, so the state trigger does
/// not pend again; popping the original afterwards clears the mark so it
/// pends once.
#[test]
fn popping_state_trigger_copy_keeps_mark_until_original_leaves() {
    let mut w = world(&PROG);
    w.create(0, stub::NO_CREATURES);
    let mut log = PendCount(0);
    let armed = gx_alloc::check::arm();
    {
        let mut pcx = PullCx::new(&PROG, &mut *w.x);
        let pended = trigger::check_state::<gx_state::journal::Full, PendCount, St>(
            &mut w.g, &mut w.d, &mut log, &mut pcx,
        )
        .expect("initial check_state");
        assert_eq!(pended, 1);
    }
    assert_eq!(log.0, 1);
    w.place();
    assert_eq!(w.stack().len(), 1);
    let orig = w.top();

    let free = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .expect("free slot");
    let dst = ObjRef {
        slot: free as u16,
        incarnation: w.g.slots[free].incarnation,
    };
    let copy_ev = Event::new(K::CopyStack, 0)
        .with_a(dst.to_u32())
        .with_b(orig.to_u32())
        .with_seat(0);
    w.act(&[copy_ev]);
    assert_eq!(w.stack().len(), 2);
    let copy = w.top();
    assert_ne!(copy, orig);
    assert_ne!(w.g.slots[copy.slot as usize].status & zone::status::COPY, 0);

    let pop_copy = Event::new(K::PopStack, 0)
        .with_a(copy.to_u32())
        .with_cause(Cause::Resolve as u8);
    w.act(&[pop_copy]);
    assert_eq!(w.stack(), &[orig.slot], "original stays on the stack");
    {
        let mut pcx = PullCx::new(&PROG, &mut *w.x);
        let pended = trigger::check_state::<gx_state::journal::Full, PendCount, St>(
            &mut w.g, &mut w.d, &mut log, &mut pcx,
        )
        .expect("check_state after copy left");
        assert_eq!(
            pended, 0,
            "copy leaving must not free the state-trigger mark"
        );
    }
    assert_eq!(
        log.0, 1,
        "TriggerPend count stays 1 while original is on stack"
    );
    assert!(w.used().is_empty());

    let pop_orig = Event::new(K::PopStack, 0)
        .with_a(orig.to_u32())
        .with_cause(Cause::Resolve as u8);
    w.act(&[pop_orig]);
    assert!(w.stack().is_empty());
    {
        let mut pcx = PullCx::new(&PROG, &mut *w.x);
        let pended = trigger::check_state::<gx_state::journal::Full, PendCount, St>(
            &mut w.g, &mut w.d, &mut log, &mut pcx,
        )
        .expect("check_state after original left");
        assert_eq!(
            pended, 1,
            "original leaving clears the mark so it pends again"
        );
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(log.0, 2);
    assert_eq!(w.used().len(), 1);
}
