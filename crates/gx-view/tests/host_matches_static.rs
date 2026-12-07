//! CR 611.3a, 303.4, 613.1e: an attached static gated on its host passing a
//! filter ("as long as enchanted creature is red") applies while the host
//! passes it and stops when the host stops passing it, whether the host is
//! recoloured in layer 5 of the same derivation or the Aura moves to another
//! host. With no host it applies to nothing. Nothing allocates.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Clause, sig};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// WUBRG colour bits (CR 105.2).
const RED: u8 = 1 << 2;
const GREEN: u8 = 1 << 4;

/// A red 2/2 creature, and a green one.
const RED_HOST: u16 = 1;
const GREEN_HOST: u16 = 2;
/// An Aura: +2/+2 to its host as long as the host is red.
const BOOST: u16 = 20;
/// An Aura: its host becomes green (layer 5).
const PAINT: u16 = 21;

const S_BOOST: [Static; 1] = [Static {
    routine: 20,
    parts: 1,
    zones: 0,
}];
const S_PAINT: [Static; 1] = [Static {
    routine: 21,
    parts: 1,
    zones: 0,
}];

struct Prog {
    red: pf::Filter,
}

/// The filter "the signature has colour bit `bits`".
fn has_colour(bits: u128) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.clauses[0] = Clause {
        mask: bits << sig::COLOURS,
        want: bits << sig::COLOURS,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            RED_HOST | GREEN_HOST => Face {
                types: CREATURE,
                colours: if card == RED_HOST { RED } else { GREEN },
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
            BOOST => &S_BOOST,
            PAINT => &S_PAINT,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (layer, op, arg, p, t) = match (routine, i) {
            (20, 0) => (layer::L7C, Op::ModPt, 0, 2, 2),
            (21, 0) => (layer::L5, Op::SetColors, u64::from(GREEN), 0, 0),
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
            filter: Filter::ATTACHED,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if card == BOOST {
            static_cond::HOST_MATCHES
        } else {
            static_cond::NONE
        }
    }
    fn static_cond_filter(&self, card: u16, _face: u8, _i: u8) -> Option<&pf::Filter> {
        (card == BOOST).then_some(&self.red)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    prog: Prog,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            prog: Prog {
                red: has_colour(u128::from(RED)),
            },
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

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        let ch = chars::get(&self.d.view(), slot).expect("slot");
        (ch.power, ch.toughness)
    }
}

/// Slots: 0 a red host, 1 a green host, 2 the boost Aura (on the red host).
fn board() -> World {
    let mut w = World::new();
    w.create(0, 0, RED_HOST);
    w.create(0, 1, GREEN_HOST);
    w.create(0, 2, BOOST);
    w.attach(2, 0);
    w
}

/// CR 611.3a: the bonus applies on a red host and not on a green one.
#[test]
fn it_applies_to_a_matching_host_only() {
    let mut w = board();
    assert_eq!(w.pt(0), (4, 4), "red host");
    assert_eq!(w.pt(1), (2, 2), "the other creature is untouched");
    w.unattach(2);
    w.attach(2, 1);
    assert_eq!(w.pt(1), (2, 2), "green host: the condition fails");
    assert_eq!(w.pt(0), (2, 2), "the old host lost the bonus");
}

/// CR 611.3a, 303.4: the Aura moves to a non-matching host and back.
#[test]
fn the_aura_moving_to_a_non_matching_host_stops_it() {
    let mut w = board();
    assert_eq!(w.pt(0), (4, 4));
    w.unattach(2);
    w.attach(2, 1);
    assert_eq!(w.pt(0), (2, 2));
    assert_eq!(w.pt(1), (2, 2));
    w.unattach(2);
    w.attach(2, 0);
    assert_eq!(w.pt(0), (4, 4), "back on the red host");
}

/// CR 613.1e, 611.3a: a host recoloured in layer 5 stops matching in the same
/// derivation, and matches again once the recolouring leaves.
#[test]
fn a_host_that_stops_being_red_stops_it() {
    let mut w = board();
    assert_eq!(w.pt(0), (4, 4));
    w.create(0, 3, PAINT);
    w.attach(3, 0);
    assert_eq!(w.pt(0), (2, 2), "the host is green now");
    w.unattach(3);
    assert_eq!(w.pt(0), (4, 4), "red again");
}

/// An Aura with no host applies to nothing.
#[test]
fn an_unattached_aura_applies_to_nothing() {
    let mut w = board();
    w.unattach(2);
    assert_eq!(w.pt(0), (2, 2));
    assert_eq!(w.pt(1), (2, 2));
}
