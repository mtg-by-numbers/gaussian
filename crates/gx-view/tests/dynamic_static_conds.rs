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
            ext: 0,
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

    /// Adds a Layer-2 `BUILTIN_CONTROL_ROUTINE` `CeRecord` giving `slot` to `seat`
    /// at record index `rec_idx` (CR 613.1b).
    fn steal_record(&mut self, rec_idx: u32, slot: u16, seat: u8) {
        use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
        use gx_state::store::d06_layers::CeRecord;
        let o = self.g.obj(slot).expect("live").to_u32();
        let mut rec = CeRecord {
            src: o,
            scope: o,
            routine: ce::BUILTIN_CONTROL_ROUTINE,
            layer: layer::L2,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        rec.set_controller(seat);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut words));
        let ev = Event::new(EventKind::CeAdd, 0).with_c(rec_idx);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &words).expect("ce add");
    }

    fn end_record(&mut self, rec_idx: u32) {
        let ev = Event::new(EventKind::CeEnd, 0).with_c(rec_idx);
        self.emit(&ev);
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

/// CR 611.3a, 702.26b: a count condition is kept by `ce` and decided inside
/// the layer walk (`chars::Walk::live`), counting its controller's permanents
/// of the type, not another seat's, and following entering and leaving.
#[test]
fn a_count_gate_follows_entering_and_leaving() {
    let mut w = World::new();
    w.create(0, 0, TINKERER);
    w.create(0, 1, URN);
    w.create(1, 2, URN);
    w.create(1, 3, URN);
    assert_eq!(w.read(0), (1, (1, 1)), "one artifact of its controller's");
    w.create(0, 4, URN);
    assert_eq!(w.read(0), (1, (3, 3)), "a second artifact entered");
    w.leave(4);
    assert_eq!(w.read(0), (1, (1, 1)), "the second artifact left");
}

/// CR 611.3a, 613.1d: a count condition reads card types after layer 4, not
/// printed types. A land with a layer-4 `AddTypes` artifact static satisfies
/// a count of 2 alongside one printed artifact; without that layer-4 part it
/// does not.
#[test]
fn a_count_gate_reads_layer4_types() {
    const STONE: u16 = 8;
    const ADD_ARTIFACT: [Static; 1] = [Static {
        routine: 42,
        parts: 1,
        zones: 0,
    }];
    struct Layer4Prog {
        add_artifact: bool,
    }
    impl Program for Layer4Prog {
        fn face(&self, card: u16, face: u8) -> Face {
            if card == STONE {
                Face {
                    types: types::LAND,
                    name: u32::from(card),
                    ..Face::default()
                }
            } else {
                Prog.face(card, face)
            }
        }
        fn statics(&self, card: u16, face: u8) -> &[Static] {
            if card == STONE {
                if face == 0 && self.add_artifact {
                    &ADD_ARTIFACT
                } else {
                    &[]
                }
            } else {
                Prog.statics(card, face)
            }
        }
        fn part(&self, routine: u16, i: u8) -> Option<Part> {
            if routine == 42 && i == 0 {
                return Some(Part {
                    ext: 0,
                    layer: layer::L4,
                    op: Op::AddTypes,
                    arg: u64::from(types::ARTIFACT),
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: Filter::SELF,
                });
            }
            Prog.part(routine, i)
        }
        fn has_static_conds(&self) -> bool {
            true
        }
        fn has_dynamic_static_conds(&self) -> bool {
            true
        }
        fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
            Prog.static_cond(card, face, i)
        }
        fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
            Prog.static_cond_arg(card, face, i)
        }
    }

    let read_with = |w: &mut World, p: &Layer4Prog, slot: usize| -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*w.g, &mut *w.d, p, &mut *w.w).expect("chars");
        assert_eq!(armed.disarm(), 0);
        let ch = chars::get(&w.d.view(), slot).expect("slot");
        (ch.power, ch.toughness)
    };

    // With the layer-4 `AddTypes` artifact part on the land: 2 artifacts.
    let mut with_part = World::new();
    with_part.create(0, 0, TINKERER);
    with_part.create(0, 1, URN);
    with_part.create(0, 2, STONE);
    let p_on = Layer4Prog { add_artifact: true };
    assert_eq!(
        read_with(&mut with_part, &p_on, 0),
        (3, 3),
        "layer-4 artifact land satisfies the count of 2"
    );
    let stone = chars::get(&with_part.d.view(), 2).expect("stone");
    assert_ne!(chars::types(&stone) & types::ARTIFACT, 0);
    with_part.leave(2);
    assert_eq!(
        read_with(&mut with_part, &p_on, 0),
        (1, 1),
        "leaving drops the count back below 2"
    );

    // With the layer-4 part removed: printed types only, 1 artifact.
    let mut without_part = World::new();
    without_part.create(0, 0, TINKERER);
    without_part.create(0, 1, URN);
    without_part.create(0, 2, STONE);
    let p_off = Layer4Prog {
        add_artifact: false,
    };
    assert_eq!(
        read_with(&mut without_part, &p_off, 0),
        (1, 1),
        "without the layer-4 part the land is not an artifact"
    );
}

/// CR 611.3a, 613.1b: a commander condition is kept by `ce` and decided inside
/// the layer walk (`chars::Walk::live`) against walked controllers: holds only
/// while the source's controller controls a commander it owns, not while the
/// commander is in the command zone, not for a plain creature or another
/// seat's commander, and not after another seat takes control of it.
#[test]
fn a_commander_gate_follows_the_commander() {
    let mut w = World::new();
    w.create(0, 0, KEEPER);
    w.create(0, 1, REGENT);
    w.create(1, 2, REGENT);
    w.designate_commander(2);
    w.create_in(0, 3, REGENT, zone::command(N));
    w.designate_commander(3);
    assert_eq!(w.read(0), (1, (1, 1)), "commander in the command zone");
    w.put(3);
    assert_eq!(w.read(0), (1, (3, 3)), "commander on the battlefield");
    w.steal_record(0, 3, 1);
    assert_eq!(w.read(0), (2, (1, 1)), "another seat controls it");
    w.end_record(0);
    assert_eq!(w.read(0), (1, (3, 3)), "control came back");
    w.leave(3);
    assert_eq!(w.read(0), (1, (1, 1)), "the commander left");
}

/// CR 611.3a, 119.1: a life-gated static is decided inside the full walk.
/// Taps and untaps on its board leave the gate where it was, and a life
/// change with no slot moving still re-tests it (the tap-only patch of a
/// full-walk board must not hide a dirty life total).
#[test]
fn a_life_gate_holds_across_taps_and_follows_life() {
    let mut w = World::new();
    w.create(0, 0, WARDEN);
    for slot in 1..7 {
        w.create(0, slot, REGENT);
    }
    w.emit(&Event::gain_life(0, 0, 25, 0));
    assert_eq!(w.read(0), (1, (3, 3)), "25 life");
    w.turn(1, EventKind::Tap);
    assert_eq!(w.read(0), (1, (3, 3)), "the gate holds across the tap");
    w.emit(&Event::lose_life(0, 0, 1, 0));
    assert_eq!(w.read(0), (1, (1, 1)), "24 life, after a tap");
    w.turn(1, EventKind::Untap);
    assert_eq!(w.read(0), (1, (1, 1)), "an untap changes nothing");
    w.emit(&Event::gain_life(0, 0, 1, 0));
    assert_eq!(w.read(0), (1, (3, 3)), "25 life again");
}

/// CR 611.3a, 613.1b, 119.1: a life condition is kept by `ce` and decided
/// inside the layer walk (`chars::Walk::live`), holding at exactly `n` life
/// and not one below; a life change alone (no slot moves) re-tests it on a
/// `chars` pull.
#[test]
fn a_life_gate_follows_life_changes() {
    let mut w = World::new();
    w.create(0, 0, WARDEN);
    w.emit(&Event::gain_life(0, 0, 24, 0));
    assert_eq!(w.read(0), (1, (1, 1)), "24 life");
    w.emit(&Event::gain_life(0, 1, 30, 0));
    assert_eq!(w.read(0), (1, (1, 1)), "another seat's life does not count");
    w.emit(&Event::gain_life(0, 0, 1, 0));
    assert_eq!(w.read(0), (1, (3, 3)), "25 life");
    w.emit(&Event::lose_life(0, 0, 1, 0));
    assert_eq!(w.read(0), (1, (1, 1)), "24 life again");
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

/// #1457 item 10 (CR 611.3a, 613.1b, 903.3, 119.1): `CONTROLS_COMMANDER` and
/// `LIFE_AT_LEAST` must evaluate inside the layer walk against Layer-2 walked
/// controllers, not the pre-sync store controller.
#[test]
fn controls_commander_reads_the_walked_controller() {
    use gx_view::ce::part::attach;
    const STEAL_CHARM: u16 = 9;
    const STEAL_STATIC: [Static; 1] = [Static {
        routine: 43,
        parts: 1,
        zones: 0,
    }];
    struct Layer2Prog;
    impl Program for Layer2Prog {
        fn face(&self, card: u16, face: u8) -> Face {
            if card == STEAL_CHARM {
                Face {
                    types: types::ENCHANTMENT,
                    attach: attach::AURA,
                    enchant: types::CREATURE,
                    name: u32::from(card),
                    ..Face::default()
                }
            } else {
                Prog.face(card, face)
            }
        }
        fn statics(&self, card: u16, face: u8) -> &[Static] {
            if card == STEAL_CHARM {
                if face == 0 { &STEAL_STATIC } else { &[] }
            } else {
                Prog.statics(card, face)
            }
        }
        fn part(&self, routine: u16, i: u8) -> Option<Part> {
            if routine == 43 && i == 0 {
                return Some(Part {
                    ext: 0,
                    layer: layer::L2,
                    op: Op::Control,
                    arg: Part::EFFECT_CONTROLLER,
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: Filter::ATTACHED,
                });
            }
            Prog.part(routine, i)
        }
        fn has_static_conds(&self) -> bool {
            true
        }
        fn has_dynamic_static_conds(&self) -> bool {
            true
        }
        fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
            Prog.static_cond(card, face, i)
        }
        fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
            Prog.static_cond_arg(card, face, i)
        }
    }

    let pull_pt = |w: &mut World, slot: usize| -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*w.g, &mut *w.d, &Layer2Prog, &mut *w.w).expect("chars");
        assert_eq!(armed.disarm(), 0);
        let ch = chars::get(&w.d.view(), slot).expect("slot");
        (ch.power, ch.toughness)
    };
    let attach = |w: &mut World, aura: u16, host: u16| {
        let a = w.g.obj(aura).expect("aura").to_u32();
        let b = w.g.obj(host).expect("host").to_u32();
        w.emit(&Event::new(EventKind::Attach, 0).with_a(a).with_b(b));
    };

    // Case 1: seat 1 steals KEEPER (slot 0, store controller still 0) via a
    // Layer-2 Aura while seat 1 controls seat 1's own commander (slot 1):
    // KEEPER's walked controller is seat 1, whose commander satisfies it.
    let mut w = World::new();
    w.create(0, 0, KEEPER);
    w.create(1, 1, REGENT);
    w.designate_commander(1);
    w.create(1, 2, STEAL_CHARM);
    attach(&mut w, 2, 0);
    assert_eq!(
        pull_pt(&mut w, 0),
        (3, 3),
        "CR 611.3a/613.1b: stolen KEEPER reads walked controller seat 1 whose commander is on board"
    );

    // Case 2: seat 0 owns KEEPER (slot 0) and commander REGENT (slot 1);
    // seat 1 steals REGENT via Layer-2 Aura (store controller still 0):
    // REGENT's walked controller is seat 1, so seat 0 no longer controls it.
    let mut w2 = World::new();
    w2.create(0, 0, KEEPER);
    w2.create(0, 1, REGENT);
    w2.designate_commander(1);
    w2.create(1, 2, STEAL_CHARM);
    attach(&mut w2, 2, 1);
    assert_eq!(
        pull_pt(&mut w2, 0),
        (1, 1),
        "CR 611.3a/613.1b: commander stolen by Layer-2 effect no longer satisfies seat 0's KEEPER"
    );

    // Case 3: seat 0 owns WARDEN (LIFE_AT_LEAST 25) at 20 life; seat 1 has 30
    // life and steals WARDEN via Layer-2 Aura (store controller still 0):
    // WARDEN's walked controller is seat 1 (30 life >= 25).
    let mut w3 = World::new();
    w3.create(0, 0, WARDEN);
    w3.emit(&Event::gain_life(0, 0, 20, 0));
    w3.emit(&Event::gain_life(0, 1, 30, 0));
    w3.create(1, 1, STEAL_CHARM);
    attach(&mut w3, 1, 0);
    assert_eq!(
        pull_pt(&mut w3, 0),
        (3, 3),
        "CR 611.3a/613.1b: stolen WARDEN reads walked controller seat 1's 30 life"
    );
}
