//! CR 726.2, 726.3, 611.3a: an attached static gated on the controller of its
//! host being (or not being) the monarch reads the designation of the seat that
//! controls the host, not the seat that controls the attachment and not whether
//! some seat is the monarch. With no host it applies to nothing; with no monarch
//! the "not the monarch" form holds. The host's controller is the one after
//! layer 2 of the same derivation (CR 613.1b, 611.3a). Nothing allocates.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::{Event, EventKind, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// A 2/2 creature.
const HOST: u16 = 1;
/// An Aura: +2/+2 to its host unless the host's controller is the monarch.
const UNLESS: u16 = 20;
/// An Aura: +2/+2 to its host while the host's controller is the monarch.
const WHILE: u16 = 21;

/// An Aura: its controller controls its host (layer 2, CR 613.1b).
const STEAL: u16 = 22;

const S_STEAL: [Static; 1] = [Static {
    routine: 22,
    parts: 1,
    zones: 0,
}];
const S_UNLESS: [Static; 1] = [Static {
    routine: 20,
    parts: 1,
    zones: 0,
}];
const S_WHILE: [Static; 1] = [Static {
    routine: 21,
    parts: 1,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            HOST => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            UNLESS => &S_UNLESS,
            WHILE => &S_WHILE,
            STEAL => &S_STEAL,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine == 22 && i == 0 {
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
        (matches!(routine, 20 | 21) && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, i: u8) -> u8 {
        match (card, i) {
            (UNLESS, 0) => static_cond::HOST_CONTROLLER_NOT_MONARCH,
            (WHILE, 0) => static_cond::HOST_CONTROLLER_MONARCH,
            _ => static_cond::NONE,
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

    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    fn create(&mut self, seat: u8, slot: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24)));
    }

    fn attach(&mut self, att: u16, host: u16) {
        let a = self.g.obj(att).expect("att live").to_u32();
        let h = self.g.obj(host).expect("host live").to_u32();
        self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }

    fn unattach(&mut self, att: u16) {
        let a = self.g.obj(att).expect("att live").to_u32();
        self.em(Event::new(EventKind::Unattach, 0).with_a(a));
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

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        let ch = chars::get(&self.d.view(), slot).expect("slot");
        (ch.power, ch.toughness)
    }
}

/// The host is seat 1's; the "unless" Aura is seat 0's.
fn board() -> World {
    let mut w = World::new();
    w.create(1, 0, HOST);
    w.create(0, 1, UNLESS);
    w.create(0, 2, WHILE);
    w.attach(1, 0);
    w.attach(2, 0);
    w
}

/// CR 726.2, 726.3: with no monarch the "unless" static holds and the "while"
/// one does not; the host's controller as the monarch flips both; another
/// seat as the monarch (including the Aura's controller) flips them back.
#[test]
fn the_hosts_controller_decides_not_the_attachments_or_any_monarch() {
    let mut w = board();
    // No monarch (CR 726.3): "unless" applies, "while" does not.
    assert_eq!(w.pt(0), (4, 4), "no monarch");
    // The host's controller (seat 1) is the monarch: only "while" applies.
    w.monarch(1);
    assert_eq!(w.pt(0), (4, 4), "host's controller is the monarch");
    // Another seat is the monarch: "unless" applies again.
    w.monarch(2);
    assert_eq!(w.pt(0), (4, 4), "a third seat is the monarch");
    // The attachments' controller (seat 0) is the monarch: no change.
    w.monarch(0);
    assert_eq!(
        w.pt(0),
        (4, 4),
        "the attachment's controller is the monarch"
    );
}

/// Both forms in one board give +2/+2 exactly once whatever the crown does,
/// so the sum above cannot tell them apart: remove one Aura at a time.
#[test]
fn each_form_alone_follows_the_crown() {
    let mut w = board();
    // Only the "unless" Aura stays attached.
    w.unattach(2);
    assert_eq!(w.pt(0), (4, 4), "unless, no monarch");
    w.monarch(1);
    assert_eq!(w.pt(0), (2, 2), "unless, host's controller is the monarch");
    w.monarch(2);
    assert_eq!(w.pt(0), (4, 4), "unless, a third seat is the monarch");
    w.monarch(0);
    assert_eq!(
        w.pt(0),
        (4, 4),
        "unless, the Aura's controller is the monarch"
    );
    w.uncrown(0);
    assert_eq!(w.pt(0), (4, 4), "unless, the crown unheld");

    // Swap to the "while" Aura only.
    w.unattach(1);
    w.attach(2, 0);
    assert_eq!(w.pt(0), (2, 2), "while, no monarch");
    w.monarch(1);
    assert_eq!(w.pt(0), (4, 4), "while, host's controller is the monarch");
    w.monarch(0);
    assert_eq!(
        w.pt(0),
        (2, 2),
        "while, the Aura's controller is the monarch"
    );
}

/// An unattached Aura has no host: neither form applies anywhere.
#[test]
fn an_unattached_aura_applies_to_nothing() {
    let mut w = board();
    w.unattach(1);
    w.unattach(2);
    assert_eq!(w.pt(0), (2, 2), "no auras attached");
    w.monarch(1);
    assert_eq!(w.pt(0), (2, 2), "monarch with no auras attached");
}

/// CR 613.1b, 611.3a: a layer-2 control change of the host in the same
/// derivation decides whose designation the condition reads. The host starts
/// as seat 1's; an Aura of seat 0 takes it, so seat 0 is its controller
/// when layer 7 applies.
#[test]
fn the_host_controller_is_read_after_layer_2_in_the_same_pass() {
    let mut w = board();
    w.create(0, 3, STEAL);
    w.attach(3, 0);
    // Seat 0 (the thief) is the monarch: the host is seat 0's in the walk,
    // so "while" applies and "unless" does not: +2/+2 once, not +4/+4 or +0.
    w.monarch(0);
    assert_eq!(w.pt(0), (4, 4), "while applies, unless does not");
    w.unattach(2);
    assert_eq!(w.pt(0), (2, 2), "unless alone: thief is the monarch");
    // The old controller (seat 1) is the monarch: it no longer controls the host.
    w.monarch(1);
    assert_eq!(
        w.pt(0),
        (4, 4),
        "unless alone: old controller is the monarch"
    );
    w.unattach(1);
    w.attach(2, 0);
    assert_eq!(
        w.pt(0),
        (2, 2),
        "while alone: old controller is the monarch"
    );
    w.monarch(0);
    assert_eq!(w.pt(0), (4, 4), "while alone: thief is the monarch");
}
