//! A layer-7c static pump whose amount is the greatest mana value among its
//! controller's commanders, wherever they are
//! (`Op::ModPtCount` with `COUNT_CMDR_MV`; CR 202.3, 613.4c, 903.3, 903.3e).
//! One commander reads in every zone, the stack included, partner commanders
//! take the maximum and not the sum (CR 903.3c), and every incremental pull
//! equals a rebuild from zero. Nothing allocates on the armed walk.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_state::event::{Event, EventKind, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{COUNT_CMDR_MV, Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::Buffer;

/// The Equipment with the static pump.
const GEAR: u16 = 1;
/// The creature it is attached to.
const HOST: u16 = 2;
/// A commander whose mana value is 2.
const CMDR_A: u16 = 3;
/// A partner commander whose mana value is 5.
const CMDR_B: u16 = 4;

const S_GEAR: [Static; 1] = [Static {
    routine: 10,
    parts: 1,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            GEAR => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                ..Face::default()
            },
            HOST => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            CMDR_A => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                mana_value: 2,
                ..Face::default()
            },
            CMDR_B => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                mana_value: 5,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == GEAR { &S_GEAR } else { &[] }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 10 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPtCount,
            arg: COUNT_CMDR_MV,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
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
        let ev = Event::zone_move(0, slot, pack_dest(zone, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.emit(&ev);
    }

    /// Designates slot `slot` its owner's commander `k` (0 or 1; CR 903.3).
    fn designate(&mut self, slot: u16, k: u8) {
        let o = self.obj(slot);
        let ev = Event::new(EventKind::Designate, 0)
            .with_a(o)
            .with_c(u32::from(designation::COMMANDER) | (u32::from(k) + 1) << 8);
        self.emit(&ev);
    }

    fn attach(&mut self, att: u16, host: u16) {
        let (a, h) = (self.obj(att), self.obj(host));
        self.emit(&Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }

    fn move_to(&mut self, slot: u16, zone: u8) {
        let o = self.obj(slot);
        self.emit(&Event::zone_move(
            0,
            o,
            pack_dest(zone, Pos::Top),
            Cause::Effect,
        ));
    }

    fn obj(&self, slot: u16) -> u32 {
        ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
        .to_u32()
    }

    /// Pulls `chars` incrementally, armed: nothing may allocate.
    fn pull(&mut self) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
    }

    fn pt(&self, slot: usize) -> (i16, i16) {
        let c = chars::get(&self.d.view(), slot).expect("slot");
        (c.power, c.toughness)
    }

    /// The incremental `chars` region equals a rebuild from zero.
    fn assert_oracle(&mut self, what: &str) {
        let mut full = Dv::ZERO;
        chars::pull(&*self.g, &mut full, &Prog, &mut *self.w).expect("rebuild");
        assert!(chars_same(&self.d, &full), "{what}: incremental differs");
    }
}

/// Every slot's `chars` entry, its buffer history aside (06 "Data").
fn chars_same(a: &Dv, b: &Dv) -> bool {
    (0..gx_state::store::n4::S).all(|si| {
        let mut x = chars::get(&a.view(), si).unwrap_or(ChEntry::ZERO);
        let mut y = chars::get(&b.view(), si).unwrap_or(ChEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    })
}

/// The gear on slot 0 and the host on slot 1, attached, on seat 0's
/// battlefield.
fn board() -> World {
    let mut w = World::new();
    w.create(0, 0, GEAR);
    w.create(0, 1, HOST);
    w.attach(0, 1);
    w
}

/// CR 202.3, 613.4c, 903.3, 903.3e: a commander counts in every zone. The
/// stack matters most: a commander being cast is there when its cost is fixed
/// (CR 601.2a, 601.2f), and a pump that dropped for the length of the cast
/// would move a cost that reads the pumped creature.
#[test]
fn one_commander_counts_in_every_zone() {
    let mut w = board();
    w.create_in(0, 2, CMDR_A, zone::command(N));
    w.designate(2, 0);

    w.pull();
    assert_eq!(w.pt(1), (4, 4), "2/2 plus the commander's mana value 2");
    w.assert_oracle("command zone");

    w.move_to(2, zone::battlefield(N));
    w.pull();
    assert_eq!(w.pt(1), (4, 4), "still on the battlefield");
    w.assert_oracle("battlefield");

    for (z, what) in [
        (zone::exile(N), "exile"),
        (zone::command(N), "command zone again"),
        (zone::stack(N), "stack"),
        (zone::graveyard(0), "graveyard"),
        (zone::hand(0), "hand"),
        (zone::library(0), "library"),
        (zone::battlefield(N), "battlefield again"),
    ] {
        w.move_to(2, z);
        w.pull();
        assert_eq!(
            w.pt(1),
            (4, 4),
            "{what}: the commander's mana value still counts"
        );
        w.assert_oracle(what);
    }
}

/// CR 903.3c: partner commanders are separate objects, so the amount is the
/// greatest of their mana values, never their sum.
#[test]
fn partner_commanders_take_the_maximum_not_the_sum() {
    let mut w = board();
    w.create_in(0, 2, CMDR_A, zone::command(N));
    w.create_in(0, 3, CMDR_B, zone::command(N));
    w.designate(2, 0);
    w.designate(3, 1);

    w.pull();
    assert_eq!(w.pt(1), (7, 7), "the greatest of 2 and 5, not the sum 7");
    w.assert_oracle("two commanders in the command zone");

    w.move_to(3, zone::battlefield(N));
    w.pull();
    assert_eq!(w.pt(1), (7, 7), "the partner on the battlefield is read");
    w.assert_oracle("a partner on the battlefield");

    w.move_to(2, zone::graveyard(0));
    w.pull();
    assert_eq!(w.pt(1), (7, 7), "the greatest is still the partner's 5");
    w.assert_oracle("the lesser commander in a graveyard");

    w.move_to(3, zone::stack(N));
    w.pull();
    assert_eq!(w.pt(1), (7, 7), "the greater commander counts on the stack");
    w.assert_oracle("the greater commander on the stack");
}

/// A permanent that is not a commander adds nothing, and the pump's source
/// itself is no commander.
#[test]
fn a_noncommander_body_adds_nothing() {
    let mut w = board();
    w.create(0, 2, HOST);
    w.pull();
    assert_eq!(w.pt(1), (2, 2));
    w.assert_oracle("no commander");
}
