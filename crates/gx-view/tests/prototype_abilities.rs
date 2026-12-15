//! A prototyped permanent keeps the printed face's abilities (CR 719.5):
//! only its power, toughness, mana cost and colour come from the prototype.
//! Face 1 of the test card has no abilities, so a reader that takes
//! abilities from the permanent's own face (face 1) loses them all.

gx_alloc::install!();

use gx_prog::spell::{Ability, On, Spell, Trigger, seat, this};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, layout};
use gx_view::derive::{self, Buffer, Source, ViewId};
use gx_view::{act_sets, chars, trig_index};

/// A Prototype card: face 0 is the printed card, face 1 the prototype.
const PROTO: u16 = 1;
const NIL: u16 = 0xFFFF;
const STATICS: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, face: u8) -> Face {
        // Printed 5/5; the prototype is a 3/3 (CR 719.2).
        Face {
            types: 1 << 3,
            power: if face == 0 { 5 } else { 3 },
            toughness: if face == 0 { 5 } else { 3 },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn layout(&self, card: u16) -> u8 {
        if card == PROTO {
            layout::PROTOTYPE
        } else {
            layout::NORMAL
        }
    }
    fn features(&self) -> Features {
        Features { faces: true, triggers: true, ..Features::NONE }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == PROTO && face == 0 {
            &STATICS
        } else {
            &[]
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 40 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (card == PROTO && face == 0 && i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                routine: 30,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == PROTO && face == 0 && i == 0).then_some(Trigger {
            on: On::Draw,
            seat: seat::YOU,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                routine: 31,
                ..Spell::EMPTY
            },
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
    /// Puts `PROTO` onto the battlefield showing `face` (a prototyped
    /// permanent shows face 1, CR 719.3b).
    fn create(&mut self, slot: u32, face: u8) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let b = u32::from(PROTO) | u32::from(face) << 16;
        let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(b);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }
    fn pull(&mut self) {
        for v in [ViewId::SbaCand, ViewId::TrigIndex, ViewId::Chars] {
            derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, v).expect("built");
        }
    }
}

/// CR 719.5: the printed mana ability and the draw trigger are on the
/// permanent whichever face it shows.
#[test]
fn a_prototyped_permanent_keeps_its_printed_activated_and_triggered_abilities() {
    let mut w = World::new();
    w.create(0, 0);
    w.create(1, 1);
    w.pull();
    let f = w.g.facts();
    let v = w.d.view();
    let class = |si| act_sets::classify(&f, &v, &Prog, si).map(|c| (c.seat, c.mana_any));
    assert_eq!(class(0), class(1), "the activated ability");
    assert!(class(1).is_some());
    let idx = trig_index::read(&*w.d).expect("current");
    assert_ne!(idx.by_object(0), NIL);
    assert_ne!(idx.by_object(1), NIL, "the trigger");
    let copies = chars::copies(v.ce_orders);
    assert_eq!(
        chars::ability_face(&Prog, copies, &w.g.slots[1], v.chars, 1),
        Some((PROTO, 0)),
        "the printed face"
    );
}

/// CR 719.5: the static ability is printed, so it applies to the
/// prototyped permanent too; its power and toughness are the prototype's.
#[test]
fn a_prototyped_permanent_keeps_its_printed_static_ability() {
    let mut w = World::new();
    w.create(0, 0);
    w.create(1, 1);
    w.pull();
    let v = w.d.view();
    assert_eq!(chars::power(&v, 0), Some(6), "printed 5 and the +1");
    assert_eq!(chars::power(&v, 1), Some(4), "prototype 3 and the +1");
    assert_eq!(chars::toughness(&v, 1), Some(4));
}
