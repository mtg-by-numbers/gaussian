//! CR 611.3a, 508.1c, 509.1b: a gate with the negation flag
//! (`static_cond::NOT` in the count byte of `static_cond_arg`) keeps its code,
//! its reader and its argument, and applies exactly while the gate does not
//! hold: a count of the controller's artifacts and the rule bit
//! of "can't attack unless ..." that follows the board between two reads.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::Buffer;

/// A 1/1 with "+2/+2 to this unless you control two artifacts".
const NO_ARTIFACTS: u16 = 1;
/// A 1/1 that can't attack unless its controller controls two artifacts.
const RESTRICTED: u16 = 3;
/// An artifact.
const URN: u16 = 4;
/// Invented Equipment: equipped creature has deathtouch during your turn;
/// otherwise, it has reach.
const DART_TUBE: u16 = 5;
/// Invented 1/1 creature to equip.
const SCOUT: u16 = 6;

const PUMP: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];
const RULE: [Static; 1] = [Static {
    routine: 41,
    parts: 1,
    zones: 0,
}];
const TURN_EQUIP: [Static; 2] = [
    Static {
        routine: 42,
        parts: 1,
        zones: 0,
    },
    Static {
        routine: 43,
        parts: 1,
        zones: 0,
    },
];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if matches!(card, URN | DART_TUBE) {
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
        match (face, card) {
            (0, NO_ARTIFACTS) => &PUMP,
            (0, RESTRICTED) => &RULE,
            (0, DART_TUBE) => &TURN_EQUIP,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (layer, op, arg, p, t, filter) = match (routine, i) {
            (40, 0) => (layer::L7C, Op::ModPt, 0, 2, 2, Filter::SELF),
            (41, 0) => (
                layer::RULES,
                Op::Rule,
                u64::from(ch_flag::CANT_ATTACK >> ch_flag::RULE_SHIFT),
                0,
                0,
                Filter::SELF,
            ),
            (42, 0) => (
                layer::L6,
                Op::AddKeywords,
                kw::DEATHTOUCH,
                0,
                0,
                Filter::ATTACHED,
            ),
            (43, 0) => (
                layer::L6,
                Op::AddKeywords,
                kw::REACH,
                0,
                0,
                Filter::ATTACHED,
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
            filter,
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
            NO_ARTIFACTS | RESTRICTED => static_cond::CONTROLS_AT_LEAST,
            DART_TUBE => static_cond::DURING_YOUR_TURN,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, i: u8) -> (u16, u8) {
        match card {
            NO_ARTIFACTS | RESTRICTED => (types::ARTIFACT, 2 | static_cond::NOT),
            DART_TUBE if i == 1 => (0, static_cond::NOT),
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
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.emit(&ev);
    }

    fn leave(&mut self, slot: u16) {
        let o = self.g.obj(slot).expect("live").to_u32();
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        self.emit(&Event::zone_move(0, o, to, Cause::Destroy));
    }

    /// Slot `slot`'s power and its `chars` flags after a pull.
    fn read(&mut self, slot: usize) -> (i16, u8) {
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        let ch = chars::get(&self.d.view(), slot).expect("slot");
        (ch.power, ch.flags)
    }
}

/// The restriction bit of `flags`.
fn cant_attack(flags: u8) -> bool {
    flags & ch_flag::CANT_ATTACK != 0
}

/// A negated count applies while the controller holds fewer than two
/// artifacts, and only their own count moves it.
#[test]
fn a_negated_count_applies_below_its_threshold() {
    let mut w = World::new();
    w.create(0, 0, NO_ARTIFACTS);
    assert_eq!(w.read(0).0, 3, "no artifacts: the static applies");
    w.create(1, 1, URN);
    w.create(1, 2, URN);
    assert_eq!(w.read(0).0, 3, "another seat's artifacts do not count");
    w.create(0, 3, URN);
    assert_eq!(w.read(0).0, 3, "one artifact: still below two");
    w.create(0, 4, URN);
    assert_eq!(w.read(0).0, 1, "two artifacts: the static is off");
    w.leave(4);
    assert_eq!(w.read(0).0, 3, "one left: it applies again");
}

/// "Can't attack unless you control two artifacts": the rule bit is set while
/// the count is short and follows the board between two reads.
#[test]
fn a_negated_count_sets_the_restriction_while_short() {
    let mut w = World::new();
    w.create(0, 0, RESTRICTED);
    assert!(cant_attack(w.read(0).1), "no artifacts: it can't attack");
    w.create(0, 1, URN);
    w.create(0, 2, URN);
    assert!(!cant_attack(w.read(0).1), "two artifacts: it can");
    w.leave(2);
    assert!(
        cant_attack(w.read(0).1),
        "one artifact left: it can't again"
    );
}

// CR 611.3a, 205.2a, 404.1, 709.4: the card types among a graveyard.

/// A 1/1 with "+2/+2 while three or more card types are in your graveyard".
const DELIRIOUS: u16 = 10;
/// An artifact card, a land creature and an enchantment.
const IDOL: u16 = 13;
const DRYAD: u16 = 14;
const SHRINE: u16 = 15;

const THRESHOLD: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];

/// The program of the gate above.
struct Gates;

impl Program for Gates {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: match card {
                IDOL => types::ARTIFACT,
                DRYAD => types::LAND | types::CREATURE,
                SHRINE => types::ENCHANTMENT,
                _ => types::CREATURE,
            },
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match (face, card) {
            (0, DELIRIOUS) => &THRESHOLD,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Prog.part(routine, i).filter(|_| routine == 40 && i == 0)
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        match card {
            DELIRIOUS => static_cond::YARD_TYPES_AT_LEAST,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        match card {
            DELIRIOUS => (0, 3),
            _ => (0, 0),
        }
    }
}

impl World {
    /// Puts card `card` of `seat` into zone `zone` as slot `slot`.
    fn put(&mut self, zone: u8, seat: u8, slot: u32, card: u16) {
        let to = pack_dest(zone, Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.emit(&ev);
    }

    /// Moves the live slot `slot` to `zone`.
    fn send(&mut self, slot: u16, zone: u8) {
        let o = self.g.obj(slot).expect("live").to_u32();
        self.emit(&Event::zone_move(
            0,
            o,
            pack_dest(zone, Pos::Top),
            Cause::Destroy,
        ));
    }

    /// Slot `slot`'s power after a pull, under the program `Gates`.
    fn power(&mut self, slot: usize) -> i16 {
        chars::pull(&*self.g, &mut *self.d, &Gates, &mut *self.w).expect("chars");
        chars::get(&self.d.view(), slot).expect("slot").power
    }
}

/// The third card type arrives and the bonus applies at once, the card leaving
/// ends it; two cards of one type, a land creature's two types and another
/// seat's graveyard count as they should (CR 205.2a).
#[test]
fn card_types_in_a_graveyard_move_a_static_both_ways() {
    let mut w = World::new();
    let yard = zone::graveyard(0);
    w.create(0, 0, DELIRIOUS);
    w.put(yard, 0, 1, IDOL);
    w.put(yard, 0, 2, IDOL);
    assert_eq!(w.power(0), 1, "two artifacts are one type");
    w.put(zone::graveyard(1), 1, 3, SHRINE);
    w.put(zone::graveyard(1), 1, 4, DRYAD);
    assert_eq!(w.power(0), 1, "another seat's graveyard is not counted");
    w.put(yard, 0, 5, DRYAD);
    assert_eq!(w.power(0), 3, "artifact, land and creature: three types");
    w.send(5, zone::hand(0));
    assert_eq!(w.power(0), 1, "the land creature left: one type again");
}

/// CR 102.1, 301.5, 611.3a: equipped creature has deathtouch during its
/// controller's turn (and not reach), and reach during an opponent's turn
/// (and not deathtouch), refreshing cleanly across turn changes.
#[test]
fn equipment_with_during_your_turn_and_otherwise_switches_keywords() {
    let mut w = World::new();
    w.emit(
        &Event::new(K::GameSetup, 0)
            .with_seat(0)
            .with_b(20)
            .with_c(2),
    );
    w.emit(&Event::new(K::TurnBegin, 0).with_seat(0));
    w.create(0, 0, SCOUT);
    w.create(0, 1, DART_TUBE);
    let scout = w.g.obj(0).expect("scout").to_u32();
    let tube = w.g.obj(1).expect("tube").to_u32();
    w.emit(&Event::new(K::Attach, 0).with_a(tube).with_b(scout));

    let kws = |w: &mut World| {
        chars::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).expect("chars");
        chars::keywords(&chars::get(&w.d.view(), 0).expect("scout"))
    };

    let own = kws(&mut w);
    assert_ne!(own & kw::DEATHTOUCH, 0, "deathtouch on your turn");
    assert_eq!(own & kw::REACH, 0, "not reach on your turn");

    w.emit(&Event::new(K::TurnBegin, 0).with_seat(1));
    let opp = kws(&mut w);
    assert_eq!(opp & kw::DEATHTOUCH, 0, "not deathtouch on opponent's turn");
    assert_ne!(opp & kw::REACH, 0, "reach on opponent's turn");

    w.emit(&Event::new(K::TurnBegin, 0).with_seat(0));
    let back = kws(&mut w);
    assert_ne!(back & kw::DEATHTOUCH, 0, "deathtouch returns on your turn");
    assert_eq!(back & kw::REACH, 0, "reach ends on your turn");
}
