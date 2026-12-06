//! Layer-2 `Op::Control` ignores a departed seat (CR 800.4a, 800.4b):
//! literal seat `p.arg`, `Part::EFFECT_CONTROLLER`, and `from_regs` `regs[0]`
//! all leave the controller unchanged when that seat's bit is set in `Facts.left`,
//! apply normally for a live seat, and invalidate/re-read the left mask per
//! refresh (including bare `SeatLeaves` and rollback). Zero allocations armed.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, Pull, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

/// Card 1: 2/2 creature.
/// Card 2: static enchantment "seat 2 controls all creatures".
const BEAR: u16 = 1;
const GIFT_ENCHANT: u16 = 2;

const STATIC_GIFT_SEAT2: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

/// Resolution routines:
/// - 100: literal seat 2 (`p.arg = 2`)
/// - 101: literal seat 3 (`p.arg = 3`)
/// - 102: `Part::EFFECT_CONTROLLER`
/// - 103: `from_regs: true` (`regs[0]` names the seat)
const R_LITERAL_SEAT2: u16 = 100;
const R_LITERAL_SEAT3: u16 = 101;
const R_EFFECT_CTL: u16 = 102;
const R_FROM_REGS: u16 = 103;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            BEAR => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 1,
                ..Face::default()
            },
            GIFT_ENCHANT => Face {
                types: ENCHANTMENT,
                name: 2,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            GIFT_ENCHANT => &STATIC_GIFT_SEAT2,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let mk = |arg: u64, from_regs: bool, filter: Filter| Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg,
            p: 0,
            t: 0,
            from_regs,
            cda: false,
            filter,
        };
        match routine {
            2 => Some(mk(2, false, ALL_CREATURES)),
            R_LITERAL_SEAT2 => Some(mk(2, false, Filter::SELF)),
            R_LITERAL_SEAT3 => Some(mk(3, false, Filter::SELF)),
            R_EFFECT_CTL => Some(mk(Part::EFFECT_CONTROLLER, false, Filter::SELF)),
            R_FROM_REGS => Some(mk(0, true, Filter::SELF)),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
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
            next_slot: 0,
        }
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let bf = zone::battlefield(4);
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(bf, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .expect("create permanent");
        assert_ne!(r, ObjRef::NONE);
        r
    }

    fn leave(&mut self, seat: u8) {
        let ev = Event::new(EventKind::SeatLeaves, 0).with_b(1u32 << seat);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .expect("seat leaves");
    }

    fn add_ce(&mut self, slot_k: u32, routine: u16, controller: u8, scope: ObjRef, regs: [i16; 3]) {
        let mut rec = CeRecord::ZERO;
        rec.routine = routine;
        rec.part = 0;
        rec.scope = scope.to_u32();
        rec.set_controller(controller);
        rec.dur_kind = dur::INDEFINITE;
        rec.set_flags(ce_flag::LOCKED);
        rec.regs = regs;
        let mut words = [0u16; RECORD_WORDS];
        record_to_words(&rec, &mut words);
        let ev = Event::new(EventKind::CeAdd, 0).with_c(slot_k);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &words).expect("ce add");
    }

    fn pull_chars(&mut self) -> Pull {
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.x).expect("pull chars")
    }

    fn entry(&self, obj: ObjRef) -> ChEntry {
        chars::get(&self.d.view(), usize::from(obj.slot)).expect("chars entry")
    }
}

fn ctl_sig_byte(e: &ChEntry) -> u8 {
    let s = u128::from_le_bytes(e.signature);
    ((s >> chars::sig::CTL) & 0xFF) as u8
}

#[test]
fn literal_effect_controller_and_regs_skip_departed_seat_and_apply_for_live() {
    let mut w = World::new();
    let bear_lit = w.put_bf(BEAR, 1);
    let bear_ctl = w.put_bf(BEAR, 1);
    let bear_reg = w.put_bf(BEAR, 1);
    let bear_live = w.put_bf(BEAR, 1);

    w.leave(2);

    // Three control records naming departed seat 2 via literal arg, EFFECT_CONTROLLER, and regs[0].
    w.add_ce(0, R_LITERAL_SEAT2, 0, bear_lit, [0; 3]);
    w.add_ce(1, R_EFFECT_CTL, 2, bear_ctl, [0; 3]);
    w.add_ce(2, R_FROM_REGS, 0, bear_reg, [2, 0, 0]);
    // One control record naming live seat 3 via literal arg.
    w.add_ce(3, R_LITERAL_SEAT3, 0, bear_live, [0; 3]);

    let armed = gx_alloc::check::arm();
    w.pull_chars();
    assert_eq!(armed.disarm(), 0, "chars pull allocated");

    for (name, obj) in [
        ("literal departed seat", bear_lit),
        ("effect controller departed", bear_ctl),
        ("regs[0] departed seat", bear_reg),
    ] {
        let e = w.entry(obj);
        assert_eq!(e.controller(), 1, "{name}: controller stays base seat 1");
        assert_eq!(ctl_sig_byte(&e), 1 << 1, "{name}: sig CTL bit stays seat 1");
    }

    let live_e = w.entry(bear_live);
    assert_eq!(live_e.controller(), 3, "live seat literal applies");
    assert_eq!(
        ctl_sig_byte(&live_e),
        1 << 3,
        "live seat sig CTL bit updated"
    );

    // A from_regs record naming live seat 3 also applies.
    let bear_reg_live = w.put_bf(BEAR, 1);
    w.add_ce(4, R_FROM_REGS, 0, bear_reg_live, [3, 0, 0]);
    let armed = gx_alloc::check::arm();
    w.pull_chars();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.entry(bear_reg_live).controller(), 3);
}

#[test]
fn left_mask_is_reread_on_seat_leaves_and_rollback() {
    let mut w = World::new();
    let bear = w.put_bf(BEAR, 1);
    let _enchant = w.put_bf(GIFT_ENCHANT, 0);

    // While seat 2 is alive, static enchantment gives bear to seat 2.
    let armed = gx_alloc::check::arm();
    w.pull_chars();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.entry(bear).controller(), 2);

    // Open an undo mark, then emit a bare SeatLeaves for seat 2.
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("open mark");
    {
        let ev = Event::new(EventKind::SeatLeaves, 0).with_b(1u32 << 2);
        emit::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &ev, &[]).expect("seat leaves");
    }

    // Bare SeatLeaves invalidates chars via SEAT_STATUS; refresh drops seat 2's static control.
    let armed = gx_alloc::check::arm();
    let p = w.pull_chars();
    assert_eq!(armed.disarm(), 0);
    assert!(
        matches!(p, Pull::Refreshed { views, .. } if views & ViewId::Chars.bit() != 0),
        "expected chars refresh after SeatLeaves, got {p:?}"
    );
    assert_eq!(
        w.entry(bear).controller(),
        1,
        "after seat 2 leaves, controller reverts to base seat 1"
    );

    // Incremental result matches a full rebuild from zeroed Derived.
    let mut fresh_d = Box::new(Dv::ZERO);
    chars::pull(&*w.g, &mut *fresh_d, &Prog, &mut *w.x).expect("full rebuild");
    assert_eq!(
        chars::get(&fresh_d.view(), usize::from(bear.slot))
            .unwrap()
            .controller(),
        1
    );

    // Rolling back SeatLeaves invalidates chars again and restores seat 2's control.
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut [], &[]).expect("rollback");
    let armed = gx_alloc::check::arm();
    w.pull_chars();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.entry(bear).controller(),
        2,
        "after rolling back SeatLeaves, seat 2 controls bear again"
    );
    assert_eq!(
        derive::pull(&*w.g, &mut *w.d, &Prog, &mut *w.x, ViewId::Chars).expect("fresh"),
        Pull::Fresh
    );
}
