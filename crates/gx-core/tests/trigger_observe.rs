//! Triggered abilities through `act`'s observe step and the `TriggerOrder`
//! frame (docs/hld/08-triggers.md; CR 603). Every engine call is armed and
//! allocates nothing.
//!
//! - a 40-creature wipe at four seats: look-back over one batch (603.10a),
//!   placement in APNAP order with each seat ordering its own (603.3b);
//! - a dies trigger keeps the LKI of its subject and source (603.3a, 603.10a, D17);
//! - "one or more" triggers once per batch (603.2c);
//! - an enters trigger is matched after the write (phase 4, 603.6a);
//! - a delayed trigger fires once and ends (603.7, 603.7b);
//! - an intervening "if" false at resolution does nothing (603.4);
//! - a state trigger pends once until it leaves the stack (603.8);
//! - a reflexive trigger (603.12);
//! - an undo mark over the wipe and its placement rolls back byte-equal (D6, D1).

gx_alloc::install!();

use gx_core::act;
use gx_core::control::{self, Ctx, DecisionKind, Env, Outcome, StoreRng};
use gx_core::trigger::{self, Resolved};
use gx_state::event::emit::{NO_LKI, pflag};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::trig_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

/// "Creature" in the signature's type bits (02-signature).
use gx_compile::layout::types::CREATURE;

/// Every card is a 3/3 creature but the state watcher.
struct Prog;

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
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: (),
}

fn world(active: u8) -> World {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    g.header.seat_fields[2] = active;
    World {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        log: (),
    }
}

impl World {
    /// A card for `owner` onto the battlefield (`ZoneMove` cause `Create`) through `act`.
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = {
            let r = gx_state::event::EmitStore::regions(&mut *self.g);
            (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .expect("a free slot")
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        let s = self.g.slots[slot];
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
    }

    fn act(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
    }

    fn pending(&self) -> Vec<gx_state::store::d08_triggers::Pending> {
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| self.g.pending[i])
            .collect()
    }

    fn n_pending(&self) -> usize {
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .count()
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

/// The 40-creature board: per seat one "another creature you control dies"
/// watcher and nine vanilla creatures (allocated before arming).
fn board(w: &mut World) -> Vec<(ObjRef, u8)> {
    let mut objs = Vec::with_capacity(40);
    for seat in 0..4u8 {
        objs.push((w.create(seat, stub::OWN_DEATH_WATCH), seat));
        for _ in 0..9 {
            objs.push((w.create(seat, stub::VANILLA), seat));
        }
    }
    objs
}

/// CR 603.10a, 603.3b: one batch kills all 40; each watcher (dying too)
/// sees its nine others through the pre-batch state, and the 36 pending
/// triggers go on the stack seat by seat from the active seat, each seat
/// ordering its own through `TriggerOrder` decisions.
#[test]
fn trigger_wipe_forty_at_four_seats_apnap() {
    let mut w = world(1);
    let objs = board(&mut w);
    let wipe: Vec<Event> = objs.iter().map(|&(o, s)| destroy(o, s)).collect();
    let mut seats = [0u8; 64];
    let mut asked = 0usize;
    let armed = gx_alloc::check::arm();
    w.act(&wipe);
    let n_pend = w.n_pending();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        {
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
            assert!(control::trigger::hook(&mut cx).unwrap().is_some());
        }
        let mut out =
            control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
        while let Ok(Outcome::Decision(dec)) = out {
            assert_eq!(dec.kind, DecisionKind::TriggerOrder);
            seats[asked] = dec.seat;
            asked += 1;
            out = control::apply::<NoJournal, (), St, StoreRng>(
                &mut w.g,
                &mut w.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            );
        }
        // The frame popped onto an empty control stack: nothing is left to run.
        assert_eq!(out, Err(control::StepError::NoGame));
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(n_pend, 36, "nine others per watcher (603.10a, 'another')");
    assert_eq!(w.n_pending(), 0);
    // Eight decisions per seat (the ninth row goes alone), APNAP from seat 1.
    assert_eq!(asked, 32);
    let want: Vec<u8> = [1u8, 2, 3, 0].iter().flat_map(|&s| [s; 8]).collect();
    assert_eq!(&seats[..32], &want[..]);
    // The stack from the top: the last seat's nine first, the active seat's at the bottom (101.4).
    let stack = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4));
    let ctl: Vec<u8> = stack
        .iter()
        .map(|&s| w.g.slots[s as usize].controller())
        .collect();
    let want: Vec<u8> = [0u8, 3, 2, 1].iter().flat_map(|&s| [s; 9]).collect();
    assert_eq!(ctl, want);
}

/// CR 603.3a, 603.10a, D17: the pending row keeps LKI images: the dying
/// subject's pre-batch `chars`, and a dying source's own row.
#[test]
fn trigger_dies_reads_the_lki() {
    let mut w = world(0);
    let watch = w.create(0, stub::OWN_DEATH_WATCH);
    let other = w.create(0, stub::VANILLA);
    let mut seen = w.d.chars[gx_state::store::d06_layers::ChEntry::SIZE * other.slot as usize
        ..gx_state::store::d06_layers::ChEntry::SIZE * (other.slot as usize + 1)]
        .to_vec();
    // An LKI copy is canonical: the derived `ChEntry.gen` (bytes 28..30) is
    // zeroed, and `changed` (30..32) carries `cast_flags & kick::MASK` (CR 702.33d).
    let ch = core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, changed);
    seen[ch - 2..ch + 2].copy_from_slice(&0u32.to_le_bytes());
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(other, 0)]);
    assert_eq!(armed.disarm(), 0);
    let p = w.pending();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].subject, other.to_u32());
    assert_eq!(p[0].source, watch.to_u32());
    assert_eq!(
        p[0].source_lki, NO_LKI,
        "the watcher is still on the battlefield"
    );
    let lki = w.g.lki[p[0].subject_lki as usize];
    assert_eq!(lki.old, other.to_u32());
    assert_eq!(lki.refs, 1);
    assert_eq!(&lki.chars_copy[..], &seen[..], "pre-batch chars (608.2h)");
    assert_eq!(lki.from, zone::battlefield(4));
    assert_eq!(lki.to, zone::graveyard(0));

    // The watcher dies with another: both LKI rows are held.
    let other2 = w.create(0, stub::VANILLA);
    let watch_now = ObjRef {
        slot: watch.slot,
        incarnation: w.g.slots[watch.slot as usize].incarnation,
    };
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(watch_now, 0), destroy(other2, 0)]);
    assert_eq!(armed.disarm(), 0);
    let p = w.pending();
    assert_eq!(p.len(), 2);
    let last = p.iter().find(|r| r.subject == other2.to_u32()).unwrap();
    assert_ne!(last.source_lki, NO_LKI);
    assert_eq!(w.g.lki[last.source_lki as usize].old, watch_now.to_u32());
}

/// CR 603.2c: "one or more" triggers once for the batch.
#[test]
fn trigger_one_or_more_once_per_batch() {
    let mut w = world(0);
    w.create(0, stub::BATCH_DEATH_WATCH);
    let a = w.create(1, stub::VANILLA);
    let b = w.create(1, stub::VANILLA);
    let c = w.create(2, stub::VANILLA);
    let armed = gx_alloc::check::arm();
    w.act(&[destroy(a, 1), destroy(b, 1), destroy(c, 2)]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.n_pending(), 1);
}

/// CR 603.6a, 603.2: an enters trigger is matched in phase 4, after the write.
#[test]
fn trigger_enters_after_write() {
    let mut w = world(0);
    w.create(0, stub::ENTER_WATCH);
    assert_eq!(w.n_pending(), 1, "it sees itself enter");
    let armed = gx_alloc::check::arm();
    w.create(3, stub::VANILLA);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.n_pending(), 2);
}

/// CR 603.7, 603.7b: a once-only delayed trigger fires the first time and
/// its record ends; the second event finds nothing.
#[test]
fn trigger_delayed_fires_once() {
    let mut w = world(0);
    let src = w.create(0, stub::VANILLA);
    let rec = Delayed {
        source: src.to_u32(),
        named: 0,
        routine: 0,
        subject_filter: 0,
        named_lki: NO_LKI,
        expires: 0xFFFF,
        kind: K::GainLife as u8,
        qualifier: 0,
        controller: 0,
        flags: 1,
        player: 0,
        reserve: 0,
        number: 0,
    };
    let gain = Event::new(K::GainLife, 0).with_seat(0).with_b(1);
    let armed = gx_alloc::check::arm();
    trigger::delay::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &rec, 0).unwrap();
    w.act(&[gain]);
    w.act(&[gain]);
    assert_eq!(armed.disarm(), 0);
    let p = w.pending();
    assert_eq!(p.len(), 1);
    assert_ne!(p[0].flags & pflag::DELAYED, 0);
    assert!(w.g.delayed_free[0] & 1 != 0, "the record ended (603.7b)");
}

/// CR 603.4: "if you have 10 or more life" triggers at 20 life, then is
/// false at resolution: the ability is removed and does nothing.
#[test]
fn trigger_intervening_if_false_at_resolution() {
    let mut w = world(0);
    w.g.seats[0].life = 20;
    w.create(0, stub::UPKEEP_IF_TEN);
    let upkeep = Event::new(K::StepBegin, 0).with_c(1).with_seat(15);
    let armed = gx_alloc::check::arm();
    w.act(&[upkeep]);
    let n = w.n_pending();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        control::trigger::hook(&mut cx).unwrap();
        let _ = control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
    }
    w.act(&[Event::new(K::LoseLife, 0).with_seat(0).with_b(15)]);
    let top = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4))[0];
    let obj = ObjRef {
        slot: top,
        incarnation: w.g.slots[top as usize].incarnation,
    };
    let hand = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::hand(0)).len();
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    let r =
        trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, obj).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(n, 1, "true at the event");
    assert_eq!(r, Resolved::Removed);
    assert_eq!(w.g.seats[0].life, 5);
    assert_eq!(
        zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::hand(0)).len(),
        hand
    );
    assert!(zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4)).is_empty());
}

/// CR 603.4, 608.2n through the real `Resolve` frame: "at the beginning of
/// your upkeep, if you have 10 or more life, draw a card" is put on the
/// stack at 20 life, and a `Resolve` frame for it runs through `step`. At
/// `life` 5 the frame's hook finds the intervening "if" false: the ability
/// is removed and nothing is drawn; at 20 it draws. Either way it leaves
/// the stack and the frame pops.
fn resolve_upkeep_if_ten_through_the_frame(life: i32) -> (usize, usize) {
    use core::mem::offset_of;
    use gx_state::store::d04_control_stack::{FrameHeader, FrameResolve};
    let mut w = world(0);
    w.g.seats[0].life = 20;
    w.create(0, stub::UPKEEP_IF_TEN);
    let lib = {
        let r = gx_state::event::EmitStore::regions(&mut *w.g);
        (0..r.slots.len())
            .find(|&i| zone::bit(r.free, i))
            .expect("a free slot")
    };
    w.act(&[Event::zone_move(
        0,
        lib as u32,
        pack_dest(zone::library(0), Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(stub::VANILLA))]);
    let upkeep = Event::new(K::StepBegin, 0).with_c(1).with_seat(15);
    let armed = gx_alloc::check::arm();
    w.act(&[upkeep]);
    assert_eq!(w.n_pending(), 1, "true at the event");
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        control::trigger::hook(&mut cx).unwrap();
        let _ = control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
    }
    if life != 20 {
        w.act(&[Event::new(K::LoseLife, 0)
            .with_seat(0)
            .with_b((20 - life) as u32)]);
    }
    let stack = |w: &World| {
        zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4)).len()
    };
    let hand = |w: &World| {
        zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::hand(0)).len()
    };
    assert_eq!(stack(&w), 1, "the trigger is on the stack");
    let top = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4))[0];
    let obj = ObjRef {
        slot: top,
        incarnation: w.g.slots[top as usize].incarnation,
    };
    let before = hand(&w);
    let slots = w.g.slots.len();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        let mut body = [0u8; FrameResolve::SIZE - FrameHeader::SIZE];
        let o = offset_of!(FrameResolve, obj) - FrameHeader::SIZE;
        body[o..o + 4].copy_from_slice(&obj.to_u32().to_le_bytes());
        let size = control::frame_size(control::FrameKind::Resolve, slots, 0);
        cx.push_sized(control::FrameKind::Resolve, size, 0, 0, &body)
            .unwrap();
        assert_eq!(cx.top().map(|t| t.kind), Some(control::FrameKind::Resolve));
        let _ = control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        assert!(cx.top().is_none(), "the Resolve frame popped");
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[0].life, life);
    assert_eq!(stack(&w), 0, "the ability left the stack (608.2n)");
    (before, hand(&w))
}

#[test]
fn trigger_intervening_if_false_through_the_resolve_frame() {
    let (before, after) = resolve_upkeep_if_ten_through_the_frame(5);
    assert_eq!(after, before, "removed, nothing drawn (603.4)");
}

#[test]
fn trigger_intervening_if_true_through_the_resolve_frame() {
    let (before, after) = resolve_upkeep_if_ten_through_the_frame(20);
    assert_eq!(after, before + 1, "the condition holds: it draws");
}

/// CR 603.8: "when you control no creatures" pends once; while it is
/// pending or on the stack it does not pend again; once it leaves the
/// stack it can.
#[test]
fn trigger_state_once_until_it_leaves() {
    let mut w = world(0);
    w.create(0, stub::NO_CREATURES);
    let armed = gx_alloc::check::arm();
    let state = |w: &mut World| {
        let mut pcx = PullCx::new(&Prog, &mut *w.x);
        trigger::check_state::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx).unwrap()
    };
    // The batch that created the source pended it (CR 603.8): one row.
    let rows = |w: &World| w.g.pending_free.iter().map(|x| x.count_zeros()).sum::<u32>();
    let tail = rows(&w) - 1;
    let first = state(&mut w);
    let again = state(&mut w);
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        control::trigger::hook(&mut cx).unwrap();
        let _ = control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
    }
    let on_stack = state(&mut w);
    let top = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4))[0];
    let obj = ObjRef {
        slot: top,
        incarnation: w.g.slots[top as usize].incarnation,
    };
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    trigger::resolve::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, obj).unwrap();
    let after = state(&mut w);
    assert_eq!(armed.disarm(), 0);
    // The batch that pops the ability checks the state itself and pends again.
    assert_eq!(rows(&w) - tail, 1);
    assert_eq!((first, again, on_stack, after), (0, 0, 0, 0));
}

/// CR 603.12: a reflexive trigger pends from the resolving routine.
#[test]
fn trigger_reflexive_pends() {
    let mut w = world(0);
    let src = w.create(2, stub::VANILLA);
    let armed = gx_alloc::check::arm();
    trigger::reflexive::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), src.to_u32(), 7, 2)
        .unwrap();
    assert_eq!(armed.disarm(), 0);
    let p = w.pending();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].controller, 2);
    assert_ne!(p[0].flags & pflag::REFLEXIVE, 0);
}

/// D6, D1: an undo mark over the wipe, its pending rows, LKI rows and their
/// placement rolls back to the same store bytes; a delayed record survives
/// a rollback of later events.
#[test]
fn trigger_rollback_byte_equal() {
    let mut w = world(1);
    let objs = board(&mut w);
    let wipe: Vec<Event> = objs.iter().map(|&(o, s)| destroy(o, s)).collect();
    let before = *w.g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    {
        let mut pcx = PullCx::new(&Prog, &mut *w.x);
        act::act::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, &wipe, &[], &[]).unwrap();
    }
    let pended = w.n_pending();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        {
            let mut cx =
                Ctx::<Undo, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
            control::trigger::hook(&mut cx).unwrap();
        }
        let mut out =
            control::step::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
        while let Ok(Outcome::Decision(dec)) = out {
            out = control::apply::<Undo, (), St, StoreRng>(
                &mut w.g,
                &mut w.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            );
        }
    }
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pended, 36);
    assert!(*w.g == before, "rollback is byte-equal");

    // A delayed record made before a mark is kept by its rollback (603.7, D1).
    let rec = Delayed {
        source: objs[0].0.to_u32(),
        named_lki: NO_LKI,
        expires: 0xFFFF,
        kind: K::GainLife as u8,
        ..Delayed::ZERO
    };
    let armed = gx_alloc::check::arm();
    trigger::delay::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &rec, 0).unwrap();
    let kept = *w.g;
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    emit::<Undo, (), St>(
        &mut w.g,
        &mut w.d,
        &mut (),
        &Event::new(K::DelayedEnd, 0).with_c(0),
        &[],
    )
    .unwrap();
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == kept);
    assert_eq!(w.g.delayed[0].kind, K::GainLife as u8);
}

/// D4: a trigger put is all or nothing. One
/// "another creature you control dies" trigger pends; an undo mark is open
/// and its buffer filled a record at a time to full. At every fill the
/// `TriggerOrder` frame runs once: a stall leaves either both the ability
/// on the stack and its row gone, or neither (never a `PushAbility` with
/// its row still pending).
#[test]
fn trigger_put_stalls_all_or_nothing() {
    let mut w = world(1);
    let _watch = w.create(1, stub::OWN_DEATH_WATCH);
    let dies = w.create(1, stub::VANILLA);
    let filler = w.create(2, stub::VANILLA);
    w.act(&[destroy(dies, 1)]);
    assert_eq!(w.n_pending(), 1);
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Prog, &mut *w.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        assert!(control::trigger::hook(&mut cx).unwrap().is_some());
    }
    open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    let mut tap = false;
    let mut fill = |g: &mut St, d: &mut Dv| {
        tap = !tap;
        let ev = if tap {
            Event::tap(1, filler.to_u32())
        } else {
            Event::new(K::Untap, 1).with_a(filler.to_u32())
        };
        emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).is_ok()
    };
    while w.g.mark_buffer.free() > 512 {
        assert!(fill(&mut w.g, &mut w.d));
    }
    let stack =
        |g: &St| zone::segment(&g.order, &g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4)).len();
    let (mut stalls, mut puts, mut whole) = (0, 0, 0);
    loop {
        let (mut g, mut d) = (Box::new(*w.g), Box::new(*w.d));
        let before = Box::new(*w.g);
        let armed = gx_alloc::check::arm();
        let out = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &Prog, &mut *w.x);
            control::step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env)
        };
        assert_eq!(armed.disarm(), 0);
        let pending = (0..g.pending.len()).any(|i| g.pending_free[i / 32] & (1 << (i % 32)) == 0);
        let on = stack(&g);
        match out {
            Err(control::StepError::Stall(_)) => {
                stalls += 1;
                // All or nothing: a stall in the put leaves the row pending,
                // nothing on the stack and the store byte-equal to its copy;
                // a stall after a whole put (the frame's pop) leaves the
                // whole put. Never a part.
                match (pending, on) {
                    (true, 0) => assert!(*g == *before, "a stall changed the store"),
                    (false, 1) => whole += 1,
                    part => panic!("a stall left a partial put {part:?}"),
                }
            }
            Ok(_) | Err(control::StepError::NoGame) => {
                puts += 1;
                assert_eq!((pending, on), (false, 1), "{out:?}");
            }
            Err(e) => panic!("unexpected error {e:?}"),
        }
        if !fill(&mut w.g, &mut w.d) {
            break;
        }
    }
    assert!(stalls > 0 && puts > 0, "stalls {stalls}, puts {puts}");
    assert!(stalls > whole, "some stall hit the put itself");
}

/// CR 702.33d, 608.2h, 113.7a: when a permanent with a pending enters trigger
/// dies to an SBA before `TriggerPut`, `PendingLki` snapshots its source LKI
/// (preserving kick bits), replays byte-equal from a `Full` log, and rolls
/// back cleanly both on batch failure and on an outer undo mark.
#[test]
fn pending_lki_captures_on_sba_death_replays_and_rolls_back() {
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(pending_lki_body)
        .expect("spawn")
        .join()
        .expect("pending_lki_body");
}

fn pending_lki_body() {
    use gx_log::replay::{Record, verify};
    use gx_state::journal::Full;

    let mut w = world(0);
    let src = w.create(0, stub::ENTER_WATCH);
    assert_eq!(w.n_pending(), 1);
    assert_eq!(w.pending()[0].source, src.to_u32());
    assert_eq!(w.pending()[0].source_lki, NO_LKI);
    // Mark the permanent as kicked once (CR 702.33d) before it dies to SBA.
    w.g.slots[src.slot as usize].cast_flags = 1;
    let sba_kill = Event::zone_move(
        0,
        src.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Sba,
    );

    // 1. Batch failure rolls back `PendingLki` emitted before `emit_rows`.
    let before_fail = Box::new(*w.g);
    let bad_row = Event::zone_move(
        0,
        ObjRef {
            slot: 99,
            incarnation: 99,
        }
        .to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Sba,
    );
    let armed = gx_alloc::check::arm();
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    let res = act::act::<Undo, (), St>(
        &mut w.g,
        &mut w.d,
        &mut (),
        &mut pcx,
        &[sba_kill, bad_row],
        &[],
        &[],
    );
    assert_eq!(armed.disarm(), 0);
    assert!(res.is_err(), "stale second row must fail the batch");
    assert!(*w.g == *before_fail, "failed batch rolls back PendingLki");

    // 2. Outer undo mark rolls back `PendingLki` + `ZoneMove` byte-equal.
    let before_undo = Box::new(*w.g);
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    act::act::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, &[sba_kill], &[], &[]).unwrap();
    let p_after = w.g.pending[0];
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        p_after.source_lki, NO_LKI,
        "PendingLki captured before undo"
    );
    assert!(*w.g == *before_undo, "outer undo rollback is byte-equal");

    // 3. Full log captures `PendingLki`, preserves kick bits, and replays byte-equal.
    let mut rec = Box::new(Record::new(*w.g));
    let armed = gx_alloc::check::arm();
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    act::act::<Full, Record<St>, St>(
        &mut w.g,
        &mut w.d,
        &mut rec,
        &mut pcx,
        &[sba_kill],
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    let p = w.pending();
    assert_eq!(p.len(), 1);
    assert_ne!(p[0].source_lki, NO_LKI, "source LKI captured on SBA death");
    let lki = w.g.lki[p[0].source_lki as usize];
    assert_eq!(lki.old, src.to_u32());
    assert_eq!(lki.refs, 1);
    assert_eq!(lki.from, zone::battlefield(4));
    assert_eq!(lki.to, zone::graveyard(0));
    let ch = gx_view::chars::from_bytes(&lki.chars_copy);
    assert_eq!(ch.changed & gx_prog::casting::kick::MASK, 1);
    verify(&rec, &w.g).expect("replay across PendingLki is byte-equal");
}
