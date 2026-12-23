//! Central CR 800.4b guards in `gx-core`:
//! - `control::follow::sync` emits no `ControlChange` and does not loop when a
//!   layer-2 control effect names a departed seat.
//! - `act::entering` drops a `ZoneMove` onto the battlefield whose entering
//!   controller (explicit row seat, stack spell controller, or card owner) has
//!   left the game, leaving the object in its current zone, while a normal
//!   entry under a live seat is unchanged.
//!
//! Every run armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{Acted, act};
use gx_core::control::follow;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::replace;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 1;
const GIFT_SEAT2: u16 = 10;
const GIFT_SEAT3: u16 = 11;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card != BEAR {
            return Face::default();
        }
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let arg = match routine {
            GIFT_SEAT2 => 2,
            GIFT_SEAT3 => 3,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

static PROG: Prog = Prog;

struct Log {
    rows: Vec<Event>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.rows.len() < self.rows.capacity() {
            self.rows.push(*ev);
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
    log: Log,
    next_slot: u16,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                rows: Vec::with_capacity(1024),
            },
            next_slot: 0,
        }
    }

    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).expect("create")
    }

    fn leave(&mut self, seat: u8) {
        let ev = Event::new(K::SeatLeaves, 0).with_b(1u32 << seat);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).expect("leave");
    }

    fn add_ce(&mut self, k: u32, routine: u16, scope: ObjRef) {
        let mut rec = CeRecord::ZERO;
        rec.routine = routine;
        rec.part = 0;
        rec.scope = scope.to_u32();
        rec.set_controller(0);
        rec.dur_kind = dur::INDEFINITE;
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        record_to_words(&rec, &mut words);
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &words)
            .expect("ce add");
    }

    fn sync(&mut self) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        follow::sync(&mut cx).expect("follow sync");
    }

    fn propose(&mut self, ev: Event) -> Acted {
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .expect("act")
    }
}

#[test]
fn follow_sync_emits_nothing_for_departed_seat_and_syncs_live_seat() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let bear = w.put(BEAR, 1, bf);
    w.leave(2);
    w.add_ce(0, GIFT_SEAT2, bear);

    let before = w.log.rows.len();
    let armed = gx_alloc::check::arm();
    w.sync();
    // Calling sync twice confirms no oscillation or repeated emissions.
    w.sync();
    assert_eq!(armed.disarm(), 0, "sync allocated");

    let changes = w.log.rows[before..]
        .iter()
        .filter(|e| e.event_kind() == Some(K::ControlChange))
        .count();
    assert_eq!(changes, 0, "no ControlChange emitted for departed seat");
    assert_eq!(
        w.g.slots[usize::from(bear.slot)].controller(),
        1,
        "store controller stays seat 1"
    );

    // Live seat 3 control effect still syncs normally.
    w.add_ce(1, GIFT_SEAT3, bear);
    let before = w.log.rows.len();
    let armed = gx_alloc::check::arm();
    w.sync();
    assert_eq!(armed.disarm(), 0);
    let changes = w.log.rows[before..]
        .iter()
        .filter(|e| e.event_kind() == Some(K::ControlChange))
        .count();
    assert_eq!(changes, 1, "one ControlChange emitted for live seat");
    assert_eq!(
        w.g.slots[usize::from(bear.slot)].controller(),
        3,
        "store controller moved to live seat 3"
    );
}

#[test]
fn entry_guard_drops_departed_seat_moves_and_keeps_live_entries() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy1 = zone::graveyard(1);
    let gy2 = zone::graveyard(2);
    let stack = zone::stack(4);

    let card_explicit = w.put(BEAR, 1, gy1);
    let card_owner_left = w.put(BEAR, 2, gy2);
    let spell_ctl_left = w.put(BEAR, 1, stack);
    w.g.slots[usize::from(spell_ctl_left.slot)].set_controller(2);
    let card_live_explicit = w.put(BEAR, 1, gy1);
    let card_live_default = w.put(BEAR, 1, gy1);

    w.leave(2);

    let armed = gx_alloc::check::arm();

    // 1. Explicit departed seat on ZoneMove: dropped, stays in graveyard.
    let ev1 = Event::zone_move(
        0,
        card_explicit.to_u32(),
        pack_dest(bf, Pos::Top),
        Cause::Effect,
    )
    .with_seat(2);
    let r1 = w.propose(ev1);
    assert!(
        matches!(
            r1,
            Acted::Done {
                emitted: 0,
                result,
                ..
            } if result & replace::result::SKIPPED != 0
        ),
        "explicit departed seat move should be skipped: {r1:?}"
    );
    assert_eq!(w.g.slots[usize::from(card_explicit.slot)].zone, gy1);

    // 2. Default seat (owner) departed on graveyard -> battlefield: dropped, stays in graveyard.
    let ev2 = Event::zone_move(
        0,
        card_owner_left.to_u32(),
        pack_dest(bf, Pos::Top),
        Cause::Effect,
    );
    let r2 = w.propose(ev2);
    assert!(
        matches!(
            r2,
            Acted::Done {
                emitted: 0,
                result,
                ..
            } if result & replace::result::SKIPPED != 0
        ),
        "departed owner entry should be skipped: {r2:?}"
    );
    assert_eq!(w.g.slots[usize::from(card_owner_left.slot)].zone, gy2);

    // 3. Default seat (spell controller) departed on stack -> battlefield: dropped, stays on stack.
    let ev3 = Event::zone_move(
        0,
        spell_ctl_left.to_u32(),
        pack_dest(bf, Pos::Top),
        Cause::Resolve,
    );
    let r3 = w.propose(ev3);
    assert!(
        matches!(
            r3,
            Acted::Done {
                emitted: 0,
                result,
                ..
            } if result & replace::result::SKIPPED != 0
        ),
        "departed stack controller entry should be skipped: {r3:?}"
    );
    assert_eq!(w.g.slots[usize::from(spell_ctl_left.slot)].zone, stack);

    // 4. Normal entry under a live explicit seat enters unchanged.
    let ev4 = Event::zone_move(
        0,
        card_live_explicit.to_u32(),
        pack_dest(bf, Pos::Top),
        Cause::Effect,
    )
    .with_seat(1);
    let r4 = w.propose(ev4);
    assert!(matches!(r4, Acted::Done { emitted: 1, .. }), "{r4:?}");
    assert_eq!(w.g.slots[usize::from(card_live_explicit.slot)].zone, bf);
    assert_eq!(
        w.g.slots[usize::from(card_live_explicit.slot)].controller(),
        1
    );

    // 5. Normal entry under default live seat (owner) enters unchanged.
    let ev5 = Event::zone_move(
        0,
        card_live_default.to_u32(),
        pack_dest(bf, Pos::Top),
        Cause::Effect,
    );
    let r5 = w.propose(ev5);
    assert!(matches!(r5, Acted::Done { emitted: 1, .. }), "{r5:?}");
    assert_eq!(w.g.slots[usize::from(card_live_default.slot)].zone, bf);
    assert_eq!(
        w.g.slots[usize::from(card_live_default.slot)].controller(),
        1
    );

    assert_eq!(armed.disarm(), 0, "entry checks allocated");
}
