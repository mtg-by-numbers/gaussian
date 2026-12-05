//! CR 611.3a, 726.2, 110.5, 506.4: a dynamic static condition makes `ce`
//! rebuild when something it reads moved, and only then (06 "Static
//! conditions"). The host-monarch conditions read the source's attach link,
//! the host and its controller, and the monarch designation; `SOURCE_UNTAPPED`
//! and `SOURCE_ATTACKING` read their own source's status and no other
//! permanent's. An unrelated event (another permanent tapping, a life
//! change) leaves `ce` alone; a code with no classification still rebuilds at
//! every pull.
//!
//! A rebuild is seen through the program: `ce`'s build asks every used slot
//! for its statics, the quiet test and the pull's own-source test only a
//! dirty one, so a pull that asked for a never-touched bystander's statics
//! rebuilt. This file holds the host-monarch cases; the status cases and a
//! random walk against a rebuild from zero follow in their own change.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::{Event, EventKind, designation, emit};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer, static_cond};
use gx_view::derive::{self, Buffer, Pull, ViewId};
use gx_view::{ce, chars};

/// A 2/2 creature: a host.
const HOST: u16 = 1;
/// A 2/2 creature nothing ever touches: the rebuild witness.
const BYSTANDER: u16 = 2;
/// A 2/2 creature that taps: the unrelated event.
const TAPPER: u16 = 3;
/// An Aura: +2/+2 to its host unless the host's controller is the monarch.
const UNLESS: u16 = 20;
/// An Aura: +2/+2 to its host while the host's controller is the monarch.
const WHILE: u16 = 21;
/// A 1/1 with "+2/+2 to this" while untapped.
const SENTRY: u16 = 30;
/// A 1/1 with "+2/+2 to this" while attacking.
const RAIDER: u16 = 31;
/// A 1/1 whose other face (face 1) has the sentry's static.
const TURNCOAT: u16 = 32;
/// A 1/1 that gets +1/+1 for each creature its controller controls: a
/// counted part, so `chars` walks the battlefield for it (CR 604.3, 613.4c).
const CROWD: u16 = 33;
/// A 1/1 with "+2/+2 to this" while its controller has 5 or more life: a
/// condition the layer walk decides (CR 119.1).
const LIFER: u16 = 34;
/// A 1/1 with "+2/+2 to this" under a condition code nothing classifies.
const ODD: u16 = 40;

/// A dynamic condition code no `dyn_code` bit names.
const UNKNOWN_COND: u8 = 200;

const fn one(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const S_UNLESS: [Static; 1] = one(20);
const S_WHILE: [Static; 1] = one(21);
const S_SENTRY: [Static; 1] = one(30);
const S_RAIDER: [Static; 1] = one(31);
const S_TURNCOAT: [Static; 1] = one(32);
const S_CROWD: [Static; 1] = one(33);
const S_LIFER: [Static; 1] = one(34);
const S_ODD: [Static; 1] = one(40);

/// The cards, counting how often `ce` asked for the bystander's statics.
#[derive(Default)]
struct Prog {
    asked: Cell<u32>,
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            UNLESS | WHILE => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                name: u32::from(card),
                ..Face::default()
            },
            _ => {
                let small = card >= SENTRY;
                Face {
                    types: CREATURE,
                    power: if small { 1 } else { 2 },
                    toughness: if small { 1 } else { 2 },
                    name: u32::from(card),
                    ..Face::default()
                }
            }
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == BYSTANDER {
            self.asked.set(self.asked.get() + 1);
        }
        match (card, face) {
            (UNLESS, _) => &S_UNLESS,
            (WHILE, _) => &S_WHILE,
            (SENTRY, _) => &S_SENTRY,
            (RAIDER, _) => &S_RAIDER,
            (TURNCOAT, 1) => &S_TURNCOAT,
            (CROWD, _) => &S_CROWD,
            (LIFER, _) => &S_LIFER,
            (ODD, _) => &S_ODD,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let filter = match routine {
            20 | 21 => Filter::ATTACHED,
            30..=34 | 40 => Filter::SELF,
            _ => return None,
        };
        let pump = Part {
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter,
        };
        (i == 0).then_some(if routine == 33 {
            Part {
                op: Op::ModPtCount,
                arg: u64::from(CREATURE) | (1 << 16),
                p: 1,
                t: 1,
                ..pump
            }
        } else {
            pump
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, face: u8, _i: u8) -> u8 {
        match (card, face) {
            (UNLESS, _) => static_cond::HOST_CONTROLLER_NOT_MONARCH,
            (WHILE, _) => static_cond::HOST_CONTROLLER_MONARCH,
            (SENTRY, _) | (TURNCOAT, 1) => static_cond::SOURCE_UNTAPPED,
            (RAIDER, _) => static_cond::SOURCE_ATTACKING,
            (LIFER, _) => static_cond::LIFE_AT_LEAST,
            (ODD, _) => UNKNOWN_COND,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        if card == LIFER { (0, 5) } else { (0, 0) }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    p: Prog,
    /// A mark is open: events are journalled for its rollback.
    marked: bool,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p: Prog::default(),
            marked: false,
        }
    }

    /// Emits `ev`; a refused event changed nothing (03 "Algorithms").
    fn try_em(&mut self, ev: Event) -> bool {
        let (g, d) = (&mut *self.g, &mut *self.d);
        if self.marked {
            emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).is_ok()
        } else {
            emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok()
        }
    }

    fn em(&mut self, ev: Event) {
        assert!(self.try_em(ev), "emit");
    }

    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }

    fn create(&mut self, seat: u8, slot: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24)));
    }

    fn attach(&mut self, att: u16, host: u16) {
        let (a, h) = (self.obj(att), self.obj(host));
        self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }

    fn control(&mut self, slot: u16, seat: u8) {
        let o = self.obj(slot);
        self.em(Event::new(EventKind::ControlChange, 0)
            .with_a(o)
            .with_seat(seat));
    }

    fn turn(&mut self, slot: u16, kind: EventKind) {
        let o = self.obj(slot);
        self.em(Event::new(kind, 0).with_a(o));
    }

    /// The crown passes to `seat`: the one holder (CR 726.3) is replaced.
    fn monarch(&mut self, seat: u8) {
        for old in 0..4 {
            if old != seat {
                self.uncrown(old);
            }
        }
        let c = u32::from(designation::MONARCH) | (1 << 8);
        self.em(Event::new(EventKind::Designate, 0)
            .with_seat(seat)
            .with_c(c));
    }

    fn uncrown(&mut self, seat: u8) {
        if self.g.seats[usize::from(seat)].designations & (1 << designation::MONARCH) == 0 {
            return;
        }
        let c = u32::from(designation::MONARCH);
        self.em(Event::new(EventKind::Undesignate, 0)
            .with_seat(seat)
            .with_c(c));
    }

    /// Pulls `ce` alone: what the pull said, and whether it rebuilt (it asked
    /// the untouched bystander for its statics).
    fn pull_ce(&mut self) -> (Pull, bool) {
        let before = self.p.asked.get();
        let armed = gx_alloc::check::arm();
        let r = derive::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w, ViewId::Ce);
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        (r.expect("ce"), self.p.asked.get() != before)
    }

    /// Whether the next pull of `ce` rebuilds.
    fn rebuilds(&mut self) -> bool {
        self.pull_ce().1
    }

    /// Pulls `chars`: whether the pull refreshed `ce` at all, and the slot's
    /// power and toughness.
    fn chars(&mut self, slot: usize) -> (bool, (i16, i16)) {
        let armed = gx_alloc::check::arm();
        let r = chars::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        let ce = matches!(r, Pull::Refreshed { views, .. } if views & ViewId::Ce.bit() != 0);
        let ch = chars::get(&self.d.view(), slot).expect("slot");
        (ce, (ch.power, ch.toughness))
    }

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        self.chars(slot).1
    }

    fn entries(&self) -> usize {
        ce::count(&self.d.view())
    }
}

/// Seat 1's host in slot 0 with seat 0's "unless" Aura (slot 1) on it, the
/// bystander in slot 2 and the tapper in slot 3; everything pulled once.
fn aura_board(aura: u16) -> World {
    let mut w = World::new();
    w.create(1, 0, HOST);
    w.create(0, 1, aura);
    w.create(2, 2, BYSTANDER);
    w.create(3, 3, TAPPER);
    w.attach(1, 0);
    let _ = w.pt(0);
    w
}

/// CR 726.2, 726.3: each change of who the monarch is rebuilds `ce` and
/// moves the host, including the crown passing between two seats (some seat
/// is the monarch before and after, so "is anyone the monarch" does not move).
#[test]
fn a_monarch_change_rebuilds_and_moves_the_host() {
    let mut w = aura_board(UNLESS);
    assert_eq!(w.pt(0), (4, 4), "no monarch");
    assert_eq!(w.entries(), 1);
    w.monarch(1);
    assert!(w.rebuilds(), "the host's controller takes the crown");
    assert_eq!((w.entries(), w.pt(0)), (0, (2, 2)));
    w.monarch(2);
    assert!(w.rebuilds(), "the crown passes to another seat");
    assert_eq!((w.entries(), w.pt(0)), (1, (4, 4)));
    w.monarch(1);
    assert!(w.rebuilds(), "the crown passes back");
    assert_eq!((w.entries(), w.pt(0)), (0, (2, 2)));
    w.uncrown(1);
    assert!(w.rebuilds(), "the crown is put down");
    assert_eq!((w.entries(), w.pt(0)), (1, (4, 4)));
}

/// The same through one pull of `chars`, with no `ce` pull of its own first:
/// the pull refreshes `ce` and then walks the host.
#[test]
fn a_monarch_change_reaches_a_pull_of_chars() {
    let mut w = aura_board(WHILE);
    assert_eq!((w.entries(), w.pt(0)), (0, (2, 2)), "no monarch, no entry");
    w.monarch(2);
    assert_eq!(w.chars(0), (true, (2, 2)), "another seat's crown");
    w.monarch(1);
    assert_eq!(w.chars(0), (true, (4, 4)), "the host's controller's crown");
    assert_eq!(w.entries(), 1);
    w.monarch(3);
    assert_eq!(w.chars(0), (true, (2, 2)), "the crown passes on");
    assert_eq!(w.entries(), 0);
}

/// CR 726.2, 613.1b: the condition reads the host's controller as the store
/// holds it, so a control change of the host rebuilds and moves it.
#[test]
fn a_host_control_change_rebuilds_and_moves_the_host() {
    let mut w = aura_board(UNLESS);
    w.monarch(2);
    assert_eq!(
        w.pt(0),
        (4, 4),
        "seat 2 is the monarch, seat 1 has the host"
    );
    w.control(0, 2);
    assert!(w.rebuilds(), "the monarch takes the host");
    assert_eq!((w.entries(), w.pt(0)), (0, (2, 2)));
    w.control(0, 3);
    assert!(w.rebuilds(), "a third seat takes the host");
    assert_eq!((w.entries(), w.pt(0)), (1, (4, 4)));
    // The Aura changing hands is not the host changing hands: nothing moves.
    w.control(1, 2);
    assert_eq!(w.pt(0), (4, 4), "the Aura's controller is not read");
}

/// CR 303.4, 704.5m: the attach link is read, so attaching, unattaching and
/// moving the Aura each rebuild.
#[test]
fn an_unrelated_event_does_not_rebuild_beside_a_host_monarch_static() {
    for aura in [UNLESS, WHILE] {
        let mut w = aura_board(aura);
        w.monarch(1);
        let want = w.pt(0);
        assert!(
            w.d.fresh_mask() & derive::DYN != 0,
            "the build recorded the condition"
        );
        // Another permanent taps and untaps.
        for kind in [EventKind::Tap, EventKind::Untap] {
            w.turn(3, kind);
            assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: {kind:?}");
            assert_eq!(w.chars(0), (false, want), "{aura}: {kind:?}");
        }
        // The host itself taps: its status is not read either.
        w.turn(0, EventKind::Tap);
        assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: the host taps");
        assert_eq!(w.chars(0), (false, want));
        // Life moves, the monarch's and another seat's.
        for seat in [1, 2] {
            w.em(Event::gain_life(0, seat, 5, 0));
            assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: life gained");
            w.em(Event::lose_life(0, seat, 2, 0));
            assert_eq!(w.pull_ce(), (Pull::Fresh, false), "{aura}: life lost");
            assert_eq!(w.chars(0), (false, want));
        }
        // And the condition still follows the crown afterwards.
        w.monarch(2);
        assert!(w.rebuilds(), "{aura}: the crown passes after the noise");
        assert_ne!(w.pt(0), want, "{aura}");
    }
}
