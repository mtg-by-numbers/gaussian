//! A trigger that works in the command zone or on the battlefield (CR 113.6b,
//! 903.6) is listed for a command-zone card and a permanent, and for no other
//! zone; a battlefield-only trigger is never listed from the command zone.

gx_alloc::install!();

use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit;
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{self, ViewId};
use gx_view::trig_index;

const EMINENT: u16 = 1;
/// A plain trigger of the battlefield.
const PLAIN: u16 = 2;

const NIL: u16 = 0xFFFF;

/// `trigger_zone` of the command-zone-or-battlefield trigger.
const BOTH: u8 = 4;

struct Prog {
    /// Whether the program says some trigger works from the command zone.
    command: bool,
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: 1 << 3,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    fn has_command_triggers(&self) -> bool {
        self.command
    }
    fn trigger_zone(&self, card: u16, _: u8, i: u8) -> u8 {
        if card == EMINENT && i == 0 { BOTH } else { 0 }
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        ((card == EMINENT || card == PLAIN) && face == 0 && i == 0).then_some(Trigger {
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
    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }
    /// Creates `card` in `to` at slot `slot`.
    fn create(&mut self, slot: u32, card: u16, to: u8) {
        self.em(
            Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card)),
        );
    }
    fn move_to(&mut self, slot: u16, to: u8) {
        let o = self.g.obj(slot).expect("live").to_u32();
        self.em(Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Effect));
    }
    /// Pulls the trigger index, armed: the head of `si`'s entries.
    fn head(&mut self, p: &Prog, si: usize) -> u16 {
        let armed = gx_alloc::check::arm();
        derive::pull(&*self.g, &mut *self.d, p, &mut *self.w, ViewId::TrigIndex).expect("built");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        trig_index::read(&*self.d).expect("current").by_object(si)
    }
}

/// CR 113.6b, 903.6: a card in the command zone lists the trigger, and so does
/// a permanent.
#[test]
fn a_command_zone_card_and_a_permanent_list_the_trigger() {
    let p = Prog { command: true };
    for to in [zone::command(N), zone::battlefield(N)] {
        let mut w = World::new();
        w.create(0, EMINENT, to);
        assert_ne!(w.head(&p, 0), NIL, "zone {to}");
    }
}

/// CR 113.6b: no other zone lists it: a hand, a graveyard, the stack, exile or
/// a library (only the graveyard and stack have rows of their own).
#[test]
fn no_other_zone_lists_the_trigger() {
    let p = Prog { command: true };
    for to in [
        zone::hand(0),
        zone::graveyard(0),
        zone::stack(N),
        zone::exile(N),
        zone::library(0),
    ] {
        let mut w = World::new();
        w.create(0, EMINENT, to);
        assert_eq!(w.head(&p, 0), NIL, "zone {to}");
    }
}

/// A trigger of the battlefield alone is not listed from the command zone, and
/// a program with no command-zone trigger lists none there.
#[test]
fn only_a_both_zones_trigger_lists_from_the_command_zone() {
    let mut w = World::new();
    w.create(0, PLAIN, zone::command(N));
    assert_eq!(w.head(&Prog { command: true }, 0), NIL);
    let mut w = World::new();
    w.create(0, EMINENT, zone::command(N));
    assert_eq!(
        w.head(&Prog { command: false }, 0),
        NIL,
        "a program without the flag pays nothing and lists nothing there"
    );
}

/// CR 400.7: a commander that goes from the battlefield to the command zone is
/// a new source (still listed), and one that leaves it for a graveyard is not
/// listed any more: the index follows the card, not the slot.
#[test]
fn the_index_follows_the_card_between_zones() {
    let p = Prog { command: true };
    let mut w = World::new();
    w.create(0, EMINENT, zone::battlefield(N));
    assert_ne!(w.head(&p, 0), NIL);
    w.move_to(0, zone::command(N));
    assert_ne!(w.head(&p, 0), NIL, "newly in the command zone");
    w.move_to(0, zone::hand(0));
    assert_eq!(w.head(&p, 0), NIL, "in a hand");
    w.move_to(0, zone::command(N));
    assert_ne!(w.head(&p, 0), NIL, "in the command zone again");
    w.move_to(0, zone::graveyard(0));
    assert_eq!(w.head(&p, 0), NIL, "in a graveyard");
}
