//! "Whenever you get energy" through `act`'s observe step (CR 107.14, 122.1,
//! 603.2): the row hears the energy counters put on its controller's seat, one
//! occurrence for the counters one instruction gives, carrying their number;
//! never another seat's, an object's counter of the same id, or a payment. An
//! undo mark over the gain and its pending row rolls back byte-equal (D6).

gx_alloc::install!();

use gx_compile::layout::types::ENCHANTMENT;
use gx_core::act;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::{Event, EventKind as K, counter, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// An enchantment, "whenever you get energy"; and one that is a creature.
const WATCHER: u16 = 5;
const ROUTINE: u16 = 77;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: ENCHANTMENT,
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
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCHER && i == 0).then(|| self.row())
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == ROUTINE).then(|| self.row())
    }
}

impl Prog {
    fn row(&self) -> Trigger<'_> {
        Trigger {
            on: On::GetsEnergy,
            seat: seat::YOU,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                routine: ROUTINE,
                ..Spell::EMPTY
            },
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

fn world() -> World {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    World {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
    }
}

impl World {
    fn act(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
    }

    /// A card for `owner` onto the battlefield.
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = {
            let r = gx_state::event::EmitStore::regions(&mut *self.g);
            (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .expect("a free slot")
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        let s = self.g.slots[slot];
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
    }

    /// The `(controller, amount)` of each pending row.
    fn pending(&self) -> Vec<(u8, u16)> {
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| (self.g.pending[i].controller, self.g.pending[i].amount))
            .collect()
    }
}

/// A seat counter row of `id`, `n` of them, for `who` (`a` is 0: no object).
fn seat_row(k: K, who: u8, id: u8, n: u32) -> Event {
    Event::new(k, 1)
        .with_seat(who)
        .with_a(0)
        .with_c(u32::from(id) | n << 8)
}

fn board() -> World {
    let mut w = world();
    w.create(1, WATCHER);
    w.create(2, WATCHER);
    w
}

/// CR 107.14, 603.2: two counters at once are one occurrence for the seat that
/// got them, and the row carries two; the other seat's watcher hears nothing.
#[test]
fn getting_energy_triggers_its_seats_watcher_once_with_the_amount() {
    let mut w = board();
    let armed = gx_alloc::check::arm();
    w.act(&[seat_row(K::AddCounters, 1, counter::ENERGY, 2)]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.pending(), vec![(1, 2)], "seat 1's watcher, amount 2");
}

/// CR 107.14: poison and rad are not energy; paying energy removes counters and
/// is not getting any; nothing put is nothing gotten.
#[test]
fn only_putting_energy_on_a_seat_is_getting_it() {
    let mut w = board();
    w.act(&[seat_row(K::AddCounters, 1, counter::POISON, 1)]);
    w.act(&[seat_row(K::AddCounters, 1, counter::RAD, 1)]);
    w.act(&[seat_row(K::AddCounters, 1, counter::ENERGY, 3)]);
    let held = w.pending().len();
    w.act(&[seat_row(K::RemoveCounters, 1, counter::ENERGY, 2)]);
    w.act(&[seat_row(K::AddCounters, 1, counter::ENERGY, 0)]);
    assert_eq!(held, 1, "only the three energy counters triggered");
    assert_eq!(w.pending().len(), 1, "a payment or an empty put adds none");
}

/// CR 122.1: an object's counter that shares the energy counter's id is not
/// energy; a row naming an object never reaches the seat test.
#[test]
fn an_objects_counter_of_the_same_id_is_not_energy() {
    let mut w = board();
    let obj = w.create(1, WATCHER);
    let before = w.pending().len();
    w.act(&[Event::new(K::AddCounters, 1)
        .with_seat(1)
        .with_a(obj.to_u32())
        .with_c(u32::from(counter::ENERGY) | 1 << 8)]);
    assert_eq!(w.pending().len(), before, "no trigger for an object's counter");
}

/// D6: a gain, its matching and its pending row roll back to the same bytes.
#[test]
fn an_undo_mark_over_a_gain_and_its_trigger_is_byte_equal() {
    let mut w = board();
    let before = *w.g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    {
        let mut pcx = PullCx::new(&Prog, &mut *w.x);
        let evs = [seat_row(K::AddCounters, 2, counter::ENERGY, 4)];
        act::act::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, &evs, &[], &[]).unwrap();
    }
    let pended = (0..w.g.pending.len())
        .filter(|&i| w.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
        .count();
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pended, 1, "the gain pended its trigger");
    assert!(*w.g == before, "rollback is byte-equal");
}
