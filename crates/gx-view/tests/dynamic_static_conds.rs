//! CR 611.3a, 604.1: a static ability whose condition reads board state
//! (`static_cond` codes from `DYNAMIC` on) applies only while the condition
//! holds, re-tested at every layer build: tapping the source removes its
//! entry, untapping brings it back, a permanent entering or leaving
//! moves a count condition, a commander entering or changing controller
//! moves a commander condition, and a life change moves a life condition
//! (CR 119.1). A "can't attack or block unless ..." static (CR 508.1c,
//! 509.1b) is not one of them: `ce` never builds it.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_state::event::{Event, EventKind, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond};
use gx_view::chars::ch_flag;
use gx_view::derive::Buffer;
use gx_view::{ce, chars};

/// A 1/1 with "+2/+2 to this" while untapped.
const SENTRY: u16 = 1;
/// A 1/1 with "+2/+2 to this" while its controller controls two artifacts.
const TINKERER: u16 = 2;
/// A noncreature permanent of the counted type.
const URN: u16 = 3;
/// A 1/1 with "+2/+2 to this" while its controller controls its commander.
const KEEPER: u16 = 4;
/// A 1/1 with "+2/+2 to this" while its controller has 25 or more life.
const WARDEN: u16 = 5;
/// A plain 1/1, a commander when designated.
const REGENT: u16 = 6;
/// A 1/1 with "this creature can't attack unless you control another creature
/// with power 4 or greater" (CR 508.1c).
const GATED: u16 = 7;

const STATICS: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];
const RULE_STATICS: [Static; 1] = [Static {
    routine: 41,
    parts: 1,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == URN {
                types::ARTIFACT
            } else {
                types::CREATURE
            },
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if face != 0 {
            &[]
        } else if matches!(card, SENTRY | TINKERER | KEEPER | WARDEN) {
            &STATICS
        } else if card == GATED {
            &RULE_STATICS
        } else {
            &[]
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (layer, op, arg, p, t) = match (routine, i) {
            (40, 0) => (layer::L7C, Op::ModPt, 0, 2, 2),
            (41, 0) => (
                layer::RULES,
                Op::Rule,
                u64::from(ch_flag::CANT_ATTACK >> ch_flag::RULE_SHIFT),
                0,
                0,
            ),
            _ => return None,
        };
        Some(Part {
            layer,
            op,
            arg,
            p,
            t,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        match card {
            SENTRY => static_cond::SOURCE_UNTAPPED,
            TINKERER => static_cond::CONTROLS_AT_LEAST,
            KEEPER => static_cond::CONTROLS_COMMANDER,
            WARDEN => static_cond::LIFE_AT_LEAST,
            GATED => static_cond::UNLESS_OTHER_POWER,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        match card {
            TINKERER => (types::ARTIFACT, 2),
            WARDEN => (0, 25),
            GATED => (0, 4),
            _ => (0, 0),
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
        }
    }

    fn emit(&mut self, ev: &Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), ev, &[]).expect("emit");
    }

    fn create(&mut self, seat: u8, slot: u32, card: u16) {
        self.create_in(seat, slot, card, zone::battlefield(N));
    }

    fn create_in(&mut self, seat: u8, slot: u32, card: u16, zone: u8) {
        let to = pack_dest(zone, Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.emit(&ev);
    }

    /// Designates slot `slot` its owner's first commander (CR 903.3).
    fn designate_commander(&mut self, slot: u16) {
        let o = self.g.obj(slot).expect("live").to_u32();
        let ev = Event::new(EventKind::Designate, 0)
            .with_a(o)
            .with_c(u32::from(designation::COMMANDER) | 1 << 8);
        self.emit(&ev);
    }

    fn put(&mut self, slot: u16) {
        let o = self.g.obj(slot).expect("live").to_u32();
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.emit(&Event::zone_move(0, o, to, Cause::Effect));
    }

    fn give(&mut self, slot: u16, seat: u8) {
        let o = self.g.obj(slot).expect("live").to_u32();
        self.emit(
            &Event::new(EventKind::ControlChange, 0)
                .with_a(o)
                .with_seat(seat),
        );
    }

    fn leave(&mut self, slot: u16) {
        let o = self.g.obj(slot).expect("live").to_u32();
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        self.emit(&Event::zone_move(0, o, to, Cause::Destroy));
    }

    fn turn(&mut self, slot: u16, kind: EventKind) {
        let o = self.g.obj(slot).expect("live").to_u32();
        self.emit(&Event::new(kind, 0).with_a(o));
    }

    /// Slot `slot`'s `chars` flags after a pull.
    fn flags(&mut self, slot: usize) -> u8 {
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        chars::get(&self.d.view(), slot).expect("slot").flags
    }

    /// Pulls `chars` (and `ce` with it): the entry count and slot `slot`'s P/T.
    fn read(&mut self, slot: usize) -> (usize, (i16, i16)) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0);
        let v = self.d.view();
        let ch = chars::get(&v, slot).expect("slot");
        (ce::count(&v), (ch.power, ch.toughness))
    }
}

/// CR 611.3a: the build leaves out the entry while its source is tapped, and
/// the refresh after an untap rebuilds it (the entry returns).
#[test]
fn an_untapped_gate_follows_tap_and_untap() {
    let mut w = World::new();
    w.create(0, 0, SENTRY);
    assert_eq!(w.read(0), (1, (3, 3)), "untapped: the static applies");
    w.turn(0, EventKind::Tap);
    assert_eq!(w.read(0), (0, (1, 1)), "tapped: no entry");
    w.turn(0, EventKind::Tap);
    assert_eq!(w.read(0), (0, (1, 1)), "still tapped");
    w.turn(0, EventKind::Untap);
    assert_eq!(w.read(0), (1, (3, 3)), "untapped again: the entry returns");
}

/// CR 611.3a, 702.26b: a count condition counts its controller's
/// permanents of the type, not another seat's, and follows entering and
/// leaving.
#[test]
fn a_count_gate_follows_entering_and_leaving() {
    let mut w = World::new();
    w.create(0, 0, TINKERER);
    w.create(0, 1, URN);
    w.create(1, 2, URN);
    w.create(1, 3, URN);
    assert_eq!(w.read(0), (0, (1, 1)), "one artifact of its controller's");
    w.create(0, 4, URN);
    assert_eq!(w.read(0), (1, (3, 3)), "a second artifact entered");
    w.leave(4);
    assert_eq!(w.read(0), (0, (1, 1)), "the second artifact left");
}

/// CR 611.3a: a commander condition holds only while the source's controller
/// controls a commander it owns: not while the commander is in the command
/// zone, not for a plain creature or another seat's commander, and not after
/// another seat takes control of it.
#[test]
fn a_commander_gate_follows_the_commander() {
    let mut w = World::new();
    w.create(0, 0, KEEPER);
    w.create(0, 1, REGENT);
    w.create(1, 2, REGENT);
    w.designate_commander(2);
    w.create_in(0, 3, REGENT, zone::command(N));
    w.designate_commander(3);
    assert_eq!(w.read(0), (0, (1, 1)), "commander in the command zone");
    w.put(3);
    assert_eq!(w.read(0), (1, (3, 3)), "commander on the battlefield");
    w.give(3, 1);
    assert_eq!(w.read(0), (0, (1, 1)), "another seat controls it");
    w.give(3, 0);
    assert_eq!(w.read(0), (1, (3, 3)), "control came back");
    w.leave(3);
    assert_eq!(w.read(0), (0, (1, 1)), "the commander left");
}

/// CR 611.3a, 119.1: a life condition holds at exactly `n` life and not one
/// below; a life change alone (no slot moves) re-tests it on a `chars` pull.
#[test]
fn a_life_gate_follows_life_changes() {
    let mut w = World::new();
    w.create(0, 0, WARDEN);
    w.emit(&Event::gain_life(0, 0, 24, 0));
    assert_eq!(w.read(0), (0, (1, 1)), "24 life");
    w.emit(&Event::gain_life(0, 1, 30, 0));
    assert_eq!(w.read(0), (0, (1, 1)), "another seat's life does not count");
    w.emit(&Event::gain_life(0, 0, 1, 0));
    assert_eq!(w.read(0), (1, (3, 3)), "25 life");
    w.emit(&Event::lose_life(0, 0, 1, 0));
    assert_eq!(w.read(0), (0, (1, 1)), "24 life again");
}

/// CR 508.1c, 509.1b, 613.4c: a "can't attack unless ..." static is not a
/// layer condition. `ce` leaves it out of the entry set, so the object gets no
/// entry of its own and no rule bit: combat reads the static when it is
/// declared (`gx-core::control::combat::rule::unless`).
#[test]
fn an_unless_static_is_never_a_layer_entry() {
    let mut w = World::new();
    w.create(0, 0, GATED);
    w.create(0, 1, REGENT);
    assert_eq!(w.read(0), (0, (1, 1)), "no entry: the static is not built");
    assert_eq!(w.flags(0) & ch_flag::CANT_ATTACK, 0, "no rule bit");
}
