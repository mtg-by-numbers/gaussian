//! `control::follow::sync`'s generation gate (#483; CR 613.1b, 108.4, 110.2).
//!
//! `sync_at` walks the battlefield segment while a layer-2 control entry is
//! live. The walk finds a permanent only when its `chars` controller differs
//! from its store controller, and both sides change only with a generation
//! that only goes up (D11): `chars`' output generation and the store
//! `CONTROLLER` facet's. A pass that gathered nothing therefore describes a
//! state where the next call has nothing to do until one of the two moves;
//! the gate stores that stamp at the end of the `sba_cand` region and skips
//! the walk while it still matches.
//!
//! Verifies:
//! 1. A pass that gathered nothing leaves the stamp, so a later board must be
//!    walked again only when a generation moved. The test writes one
//!    permanent's store controller **directly in the store** (a deliberate
//!    inconsistency that only a gate can ignore: no event, so no generation
//!    moves) and the next sync emits nothing.
//! 2. Ending the control record still returns control: the `CeEnd` moves the
//!    `CONTROLLER` generation, so the gate opens and every row comes back.
//! 3. A creature moved onto the battlefield under the live effect is
//!    followed: its `chars` entry is new, so `chars`' output generation moves.
//! 4. A zeroed `derived` never trusts the stamp: the stamp and both
//!    generations read 0, and a zeroed `derived` must still walk and emit what
//!    a fresh world does.
//!
//! Every `follow::sync` call allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::follow;
use gx_core::control::{Ctx, Env, StoreRng};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, ce_scope, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;

const STUB_CREATURE: u16 = 10;
const RT_STEAL: u16 = 7;
/// The seat the live control entry hands every creature to.
const SEAT_CONTROLS: u8 = 1;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card != STUB_CREATURE {
            return Face::default();
        }
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    /// A control static that takes every creature: the record's scope is
    /// `ce_scope::NONE`, so the filter decides membership and a creature that
    /// arrives later joins (CR 613.1b, 110.2).
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == RT_STEAL && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
}

static BOOK: Book = Book;

#[derive(Clone)]
struct CaptureLog {
    rows: Vec<Event>,
}

impl CaptureLog {
    fn new() -> Self {
        Self {
            rows: Vec::with_capacity(2048),
        }
    }

    /// The `ControlChange` rows since `start`, as (object, seat).
    fn control_changes_since(&self, start: usize) -> Vec<(u32, u8)> {
        self.rows[start..]
            .iter()
            .filter(|ev| ev.event_kind() == Some(K::ControlChange))
            .map(|ev| (ev.a, ev.seat()))
            .collect()
    }
}

impl FullLog for CaptureLog {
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
    log: CaptureLog,
    perms: Vec<ObjRef>,
    next_slot: u16,
    next_ce: u32,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: CaptureLog::new(),
            perms: Vec::new(),
            next_slot: 0,
            next_ce: 0,
        }
    }

    fn clone_state(&self) -> Self {
        Self {
            g: Box::new(*self.g),
            d: Box::new(*self.d),
            x: Box::new(Scratch::ZERO),
            log: CaptureLog::new(),
            perms: self.perms.clone(),
            next_slot: self.next_slot,
            next_ce: self.next_ce,
        }
    }

    fn put(&mut self, card: u16, owner: u8, to: u8, pos: Pos) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(to, pos), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[])
            .expect("create")
    }

    /// Adds an indefinite layer-2 control entry that takes every creature.
    /// Its source is the first permanent; the filter, not the scope, decides
    /// membership.
    fn control_all(&mut self, new_ctl: u8) -> u32 {
        let k = self.next_ce;
        self.next_ce += 1;
        let mut rec = CeRecord {
            src: self.perms[0].to_u32(),
            scope: ce_scope::NONE,
            routine: RT_STEAL,
            layer: layer::L2,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        rec.set_controller(new_ctl);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut words));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &words)
            .expect("ce add");
        k
    }

    /// Ends record `k` with a real event, so its layer-2 result stops.
    fn end(&mut self, k: u32) {
        let ev = Event::new(K::CeEnd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[])
            .expect("ce end");
    }

    fn controller(&self, obj: ObjRef) -> u8 {
        self.g.slots[usize::from(obj.slot)].controller()
    }

    fn owner(&self, obj: ObjRef) -> u8 {
        self.g.slots[usize::from(obj.slot)].owner()
    }

    /// One `follow::sync` with the checking allocator armed; returns the
    /// (object, seat) of every `ControlChange` it emitted.
    fn sync(&mut self) -> Vec<(u32, u8)> {
        let before = self.log.rows.len();
        let armed = gx_alloc::check::arm();
        {
            let mut rng = StoreRng;
            let mut env = Env::new(&mut rng, &BOOK, &mut *self.x);
            let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut env,
            );
            follow::sync(&mut cx).expect("follow sync");
        }
        assert_eq!(armed.disarm(), 0, "follow::sync allocated");
        self.log.control_changes_since(before)
    }
}

/// A four-seat board of `count` creatures with a live control entry that
/// hands every one of them to [`SEAT_CONTROLS`].
fn controlled_board(count: usize) -> World {
    let mut w = World::new();
    let bf = zone::battlefield(n4::N);
    for i in 0..count {
        let p = w.put(STUB_CREATURE, (i % 4) as u8, bf, Pos::Bottom);
        w.perms.push(p);
    }
    w.control_all(SEAT_CONTROLS);
    w
}

/// #483: a board with nothing to move is not walked again. The store write
/// below is a deliberate inconsistency (no event, so no generation moves):
/// the gate trusts its stamp, where a walk always finds the difference.
#[test]
fn an_unchanged_board_is_not_walked_again() {
    let mut w = controlled_board(30);
    let settled = w.sync();
    assert!(!settled.is_empty(), "the first sync settles the board");
    for &p in &w.perms {
        assert_eq!(
            w.controller(p),
            SEAT_CONTROLS,
            "life 2 hands over every creature"
        );
    }

    let p = w.perms[10];
    let other = (w.controller(p) + 1) % 4;
    assert_ne!(
        other, SEAT_CONTROLS,
        "a store controller the `chars` one differs from"
    );
    w.g.slots[usize::from(p.slot)].set_controller(other);

    let again = w.sync();
    assert!(
        again.is_empty(),
        "an unchanged board must not be walked again: {again:?}"
    );
    assert_eq!(
        w.controller(p),
        other,
        "the gate left the store write alone: nothing walked it back"
    );
}

/// #483 (CR 613.1b, 108.4): ending the effect still returns control. The
/// `CeEnd` moves the `CONTROLLER` generation, so the gate opens.
#[test]
fn a_control_change_is_still_followed() {
    let mut w = controlled_board(30);
    assert!(!w.sync().is_empty(), "the board settles under the effect");
    w.end(0);

    let rows = w.sync();
    let want: Vec<(u32, u8)> = w
        .perms
        .iter()
        .filter(|&&p| w.owner(p) != SEAT_CONTROLS)
        .map(|&p| (p.to_u32(), w.owner(p)))
        .collect();
    assert!(!want.is_empty(), "some permanents return to another seat");
    assert_eq!(rows, want, "every returning ControlChange comes back");
    for &p in &w.perms {
        assert_eq!(w.controller(p), w.owner(p), "control returned to the owner");
    }
}

/// #483 (CR 613.1b, 110.2): a permanent that arrives under the live effect is
/// followed. Its `chars` entry is new, so `chars`' output generation moves.
#[test]
fn a_new_permanent_under_a_control_effect_is_followed() {
    let mut w = controlled_board(30);
    assert!(!w.sync().is_empty(), "the board settles under the effect");

    let bf = zone::battlefield(n4::N);
    let fresh = w.put(STUB_CREATURE, 2, bf, Pos::Bottom);
    assert_eq!(w.controller(fresh), 2, "it arrives its owner's");

    let rows = w.sync();
    assert_eq!(
        rows,
        vec![(fresh.to_u32(), SEAT_CONTROLS)],
        "the arrival is followed, and nothing else moves"
    );
    assert_eq!(w.controller(fresh), SEAT_CONTROLS, "the effect took it");
}

/// #483: a zeroed `derived` never trusts the stamp. Stamp and both
/// generations read 0, and a zeroed `derived` must still walk: it emits what
/// a world whose `derived` still holds the events' generations does.
#[test]
fn a_zeroed_derived_never_trusts_a_stale_stamp() {
    let w = controlled_board(30);
    let mut fresh = w.clone_state();
    let mut zeroed = w.clone_state();
    *zeroed.d = Dv::ZERO;

    let want = fresh.sync();
    let got = zeroed.sync();
    assert_eq!(want.len(), 22, "the first sync settles the board");
    assert_eq!(got, want, "a zeroed `derived` emits what a fresh one does");
    assert!(*zeroed.g == *fresh.g, "and leaves the same store");
}
