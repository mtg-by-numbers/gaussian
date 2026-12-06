//! CR 607.2a, 613.4b, 613.1d, 611.3a: while some card exiled with a source is a
//! creature card, the source's base size is the last such card's (the linked
//! card in exile with the greatest timestamp, CR 613.7) and it adds that card's
//! creature types; a pull sees a card enter or leave exile.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, linked, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// The source: a 1/1 with the two linked parts, gated on a linked creature card.
const WARDEN: u16 = 1;
/// A 3/4 creature card of creature type 11, a 5/6 of type 12, a noncreature.
const BEAR: u16 = 2;
const WURM: u16 = 3;
const URN: u16 = 4;

const STATICS: [Static; 1] = [Static {
    routine: 60,
    parts: 2,
    zones: 4,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            BEAR => (types::CREATURE, 3, 4),
            WURM => (types::CREATURE, 5, 6),
            URN => (types::ARTIFACT, 0, 0),
            _ => (types::CREATURE, 1, 1),
        };
        Face {
            types,
            power,
            toughness,
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        [if card == BEAR { 11 } else { 12 }, 0, 0, 0]
    }
    fn subtype_types(&self, _id: u16) -> u16 {
        types::CREATURE
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == WARDEN { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (layer, op, kind) = match (routine, i) {
            (60, 0) => (layer::L7B, Op::SetPt, linked::SET_PT),
            (60, 1) => (layer::L4, Op::AddChosenType, linked::ADD_TYPES),
            _ => return None,
        };
        let (arg, filter) = (linked::arg(kind, 0), Filter::SELF);
        let (ext, p, t, from_regs, cda) = (0, 0, 0, false, false);
        Some(Part {
            ext,
            layer,
            op,
            arg,
            p,
            t,
            from_regs,
            cda,
            filter,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if card == WARDEN {
            static_cond::LINKED_CREATURE_CARD
        } else {
            0
        }
    }
}

struct World(Box<St>, Box<Dv>, Box<Scratch>);

impl World {
    fn emit(&mut self, ev: &Event) {
        emit::<NoJournal, (), St>(&mut self.0, &mut self.1, &mut (), ev, &[]).expect("emit");
    }

    fn create(&mut self, slot: u32, card: u16, zone: u8) {
        let to = pack_dest(zone, Pos::Bottom);
        self.emit(&Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)));
    }

    /// Exiles a new `card` into `slot`, linked to the warden in slot 0: a
    /// `LINK` row, owner the card, value the exiler's tag.
    fn exile_with(&mut self, slot: u32, card: u16) {
        self.create(slot, card, zone::exile(N));
        let o = self.0.obj(slot as u16).expect("live").to_u32();
        let src = self.0.obj(0).expect("live");
        let tag = (src.slot & 0x0FFF) | ((src.incarnation & 0x000F) << 12);
        self.emit(
            &Event::new(EventKind::LinkSet, 0)
                .with_a(o)
                .with_b(u32::from(tag) << 16),
        );
    }

    fn leave(&mut self, slot: u16) {
        let o = self.0.obj(slot).expect("live").to_u32();
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        self.emit(&Event::zone_move(0, o, to, Cause::Effect));
    }

    /// The warden's power, toughness and subtype cells after a pull.
    fn read(&mut self) -> (i16, i16, [u16; 8]) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.0, &mut *self.1, &Prog, &mut *self.2).expect("chars");
        assert_eq!(armed.disarm(), 0);
        let e = chars::get(&self.1.view(), 0).expect("slot");
        (e.power, e.toughness, e.subtypes)
    }
}

fn world() -> World {
    let mut w = World(
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    w.create(0, WARDEN, zone::battlefield(N));
    w
}

/// A creature card gives its size and type, a noncreature card changes nothing,
/// the last card exiled wins, and a card leaving exile is no longer linked.
#[test]
fn a_linked_creature_card_gives_its_size_and_types() {
    let mut w = world();
    assert_eq!(w.read(), (1, 1, [0; 8]));
    w.exile_with(1, URN);
    assert_eq!(w.read(), (1, 1, [0; 8]), "no creature card");
    w.exile_with(2, BEAR);
    let (p, t, subs) = w.read();
    assert_eq!((p, t), (3, 4));
    assert!(subs.contains(&11), "{subs:?}");
    // The last card exiled is the one that counts, until it leaves.
    w.exile_with(3, WURM);
    let (p, t, subs) = w.read();
    assert_eq!((p, t), (5, 6));
    assert!(subs.contains(&12) && !subs.contains(&11), "{subs:?}");
    w.leave(3);
    assert_eq!(w.read().0, 3, "the earlier card is the last one left");
    w.leave(2);
    assert_eq!(w.read(), (1, 1, [0; 8]), "the card left exile");
}
