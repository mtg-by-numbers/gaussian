//! A printed "when you lose control of this" row (CR 603.10d) hears its source
//! leave the battlefield, for any zone: an object there has no controller (CR
//! 109.4), and the ability looks back at who controlled it. A row that names who
//! gains control hears no such move, for nobody does.

gx_alloc::install!();

use gx_core::act;
use gx_prog::filter::Filter;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 1;
const ROUTINE: u16 = 21;

/// One card whose one trigger row is on a change of control, with these seats.
struct Book(u8);

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == CARD && i == 0).then_some(Trigger {
            on: On::ControlChange,
            seat: self.0,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                routine: ROUTINE,
                ..Spell::EMPTY
            },
        })
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == ROUTINE)
            .then(|| self.trigger(CARD, 0, 0))
            .flatten()
    }
}

/// The controllers of the triggers that pend as seat 2's permanent goes to `dest`.
fn pended(seats: u8, dest: u8) -> Vec<u8> {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut x, book) = (Box::new(Scratch::ZERO), Book(seats));
    let mut run = |g: &mut St, ev: Event| {
        let mut pcx = PullCx::new(&book, &mut *x);
        act::act::<NoJournal, (), St>(g, &mut d, &mut (), &mut pcx, &[ev], &[], &[])
            .expect("the move");
    };
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let made = Event::zone_move(0, 0, bf, Cause::Create).with_b(u32::from(CARD) | 2 << 24);
    run(&mut g, made);
    let obj = ObjRef {
        slot: 0,
        incarnation: g.slots[0].incarnation,
    };
    let away = pack_dest(dest, Pos::Bottom);
    run(&mut g, Event::zone_move(0, obj.to_u32(), away, Cause::Effect));
    (0..g.pending.len())
        .filter(|&i| !zone::bit(&g.pending_free, i))
        .map(|i| {
            assert_eq!(g.pending[i].source, obj.to_u32(), "the object as it was");
            g.pending[i].controller
        })
        .collect()
}

#[test]
fn a_printed_loss_of_control_row_hears_its_source_leave() {
    let loses = seat::control(seat::YOU, seat::ANY);
    for dest in [
        zone::graveyard(2),
        zone::exile(n4::N),
        zone::hand(2),
        zone::library(2),
    ] {
        assert_eq!(pended(loses, dest), [2], "zone {dest}");
    }
}

#[test]
fn a_row_that_names_who_gains_control_does_not() {
    for to in [seat::YOU, seat::OPPONENT] {
        let seats = seat::control(seat::YOU, to);
        assert!(pended(seats, zone::graveyard(2)).is_empty(), "to {to}");
    }
}
