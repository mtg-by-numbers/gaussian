//! CR 726.5: a continuous effect whose result depends on who is the monarch
//! does nothing if no player is the monarch.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_state::event::{Event, EventKind, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// A 2/2 with "+1/+1 to creatures you control" gated on the monarch.
const CROWN_GUARD: u16 = 1;
/// A plain 2/2 with no abilities.
const FIELD_GUARD: u16 = 2;

const STATICS: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: types::CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == CROWN_GUARD && face == 0 {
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
            filter: Filter {
                types_any: types::CREATURE,
                ctl: Rel::You,
                ..Filter::default()
            },
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == CROWN_GUARD && face == 0 && i == 0 {
            static_cond::MONARCH
        } else {
            static_cond::NONE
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

    fn create(&mut self, seat: u8, slot: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("create");
    }

    fn designate_monarch(&mut self, seat: u8) {
        let c = u32::from(designation::MONARCH) | (1 << 8);
        let ev = Event::new(EventKind::Designate, 0)
            .with_seat(seat)
            .with_c(c);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("designate");
    }

    fn undesignate_monarch(&mut self, seat: u8) {
        let ev = Event::new(EventKind::Undesignate, 0)
            .with_seat(seat)
            .with_c(u32::from(designation::MONARCH));
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .expect("undesignate");
    }

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0);
        let v = self.d.view();
        let ch = chars::get(&v, slot).expect("slot");
        (ch.power, ch.toughness)
    }
}

/// CR 726.5, 726.3: with no monarch, the monarch-gated static does nothing;
/// once any seat becomes the monarch it applies; when undesignated (no holder)
/// it stops applying again.
#[test]
fn monarch_gated_static_applies_only_while_a_monarch_exists() {
    let mut w = World::new();
    w.create(0, 0, CROWN_GUARD);
    w.create(0, 1, FIELD_GUARD);
    w.create(1, 2, FIELD_GUARD);

    // No seat holds the monarch designation: printed 2/2.
    assert_eq!(w.pt(0), (2, 2), "banner creature with no monarch");
    assert_eq!(w.pt(1), (2, 2), "ally creature with no monarch");
    assert_eq!(w.pt(2), (2, 2), "opponent creature with no monarch");

    // Any seat (here seat 1, not seat 0) becomes the monarch: seat 0's static turns on.
    w.designate_monarch(1);
    assert_eq!(w.pt(0), (3, 3), "banner creature while seat 1 is monarch");
    assert_eq!(w.pt(1), (3, 3), "ally creature while seat 1 is monarch");
    assert_eq!(w.pt(2), (2, 2), "opponent creature unaffected by Rel::You");

    // Monarch undesignated (no holder, CR 726.3): static stops applying.
    w.undesignate_monarch(1);
    assert_eq!(w.pt(0), (2, 2), "banner creature after undesignate");
    assert_eq!(w.pt(1), (2, 2), "ally creature after undesignate");
    assert_eq!(w.pt(2), (2, 2), "opponent creature after undesignate");
}
