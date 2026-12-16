//! The controller of a seat knows what that seat comes to know (CR 724.4): a
//! draw into the controlled seat's hand, a `LookAt`, a `Reveal` and a
//! `TurnFaceDown` give the controller the `known` bit and nobody else; with no
//! controller the masks are the ones a game without the fact makes. The fact is
//! the seat facts' `ctl_by` byte (id `CONTROLLED_BY`, seat + 1). A fold that
//! ignores the fact (the mutant `player-control-no-sight`, whose scenario waits
//! for the `knows` line of #3497 PR 2) fails four of these five tests.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Facts word and seat facts";
//! docs/rules/724-730-control-designations-subgames.md.

gx_alloc::install!();

use gx_state::event::verify::StoreFacets;
use gx_state::event::{Event, EventKind as K, WRITES, designation as des, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const SEATS: u8 = 4;

/// Emits armed and checks the write-set.
fn em(g: &mut St, d: &mut Dv, e: Event) {
    let before = *g;
    let armed = gx_alloc::check::arm();
    emit::<NoJournal, (), St>(g, d, &mut (), &e, &[]).unwrap();
    assert_eq!(armed.disarm(), 0, "emit allocated");
    assert_eq!(before.touched(g) & !WRITES[e.kind as usize], 0, "kind {} wrote outside its set", e.kind);
}

fn create(g: &mut St, d: &mut Dv, slot: u16, owner: u8, to: u8) {
    let ev = Event::zone_move(0, slot.into(), pack_dest(to, Pos::Bottom), Cause::Create)
        .with_b((100 + u32::from(slot)) | (u32::from(owner) << 24));
    em(g, d, ev);
}

/// A four-seat game with three library cards a seat (slots 3s..3s+3), the
/// battlefield empty; `ctl` gives seat 1 the controller `ctl - 1` (0 none).
fn game(ctl: u8) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(7));
    let mut d = Box::new(Dv::ZERO);
    for s in 0..SEATS {
        for i in 0..3 {
            create(&mut g, &mut d, u16::from(s) * 3 + i, s, zone::library(usize::from(s)));
        }
    }
    if ctl != 0 {
        let by = Event::new(K::Designate, 1).with_seat(1).with_c(u32::from(des::CONTROLLED_BY) | u32::from(ctl) << 8);
        em(&mut g, &mut d, by);
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).unwrap().to_u32()
}

fn known(g: &St, slot: u16) -> u8 {
    g.slots[usize::from(slot)].known
}

fn draw(g: &mut St, d: &mut Dv, seat: u8, slot: u16) {
    let o = obj(g, slot);
    em(g, d, Event::draw(1, seat, o));
}

/// A draw into the controlled seat's hand: the owner and its controller know
/// the card, the other two seats do not (CR 402.3, 724.4).
#[test]
fn a_draw_for_a_controlled_seat_is_known_to_its_controller_only() {
    let (mut g, mut d) = game(3 + 1); // seat 1 is controlled by seat 3
    draw(&mut g, &mut d, 1, 3);
    assert_eq!(known(&g, 3), 0b1010);
    // Seat 2 is not controlled: the owner alone.
    draw(&mut g, &mut d, 2, 6);
    assert_eq!(known(&g, 6), 0b0100);
}

/// `LookAt` of the controlled seat gives the controller the bit with it; a
/// look for another seat does not.
#[test]
fn a_look_at_for_a_controlled_seat_reaches_its_controller_only() {
    let (mut g, mut d) = game(1); // seat 1 is controlled by seat 0
    let look = Event::new(K::LookAt, 1).with_a(obj(&g, 3)).with_b(0b10);
    em(&mut g, &mut d, look);
    assert_eq!(known(&g, 3), 0b0011);
    let other = Event::new(K::LookAt, 1).with_a(obj(&g, 6)).with_b(0b100);
    em(&mut g, &mut d, other);
    assert_eq!(known(&g, 6), 0b0100);
    // Reveal takes the same widening.
    let rev = Event::new(K::Reveal, 1).with_a(obj(&g, 4)).with_b(0b10);
    em(&mut g, &mut d, rev);
    assert_eq!(known(&g, 4), 0b0011);
    // Multi-seat partial LookAt widens only the controlled seat in the mask.
    let pair = Event::new(K::LookAt, 1).with_a(obj(&g, 5)).with_b(0b0110);
    em(&mut g, &mut d, pair);
    assert_eq!(known(&g, 5), 0b0111);
    // Conceal removes only the named mask, not the widened controller bit.
    let hide = Event::new(K::Conceal, 1).with_a(obj(&g, 5)).with_b(0b0010);
    em(&mut g, &mut d, hide);
    assert_eq!(known(&g, 5), 0b0101);
}

/// A permanent turned face down is known to its controller (CR 708.5) and to
/// that controller's controller.
#[test]
fn a_face_down_permanent_of_a_controlled_seat_is_known_to_its_controller() {
    for (ctl, want) in [(0u8, 0b0010u8), (3 + 1, 0b1010)] {
        let (mut g, mut d) = game(ctl);
        let bf = zone::battlefield(usize::from(SEATS));
        let mv = Event::zone_move(1, obj(&g, 3), pack_dest(bf, Pos::Bottom), Cause::Effect);
        em(&mut g, &mut d, mv);
        let down = Event::new(K::TurnFaceDown, 1).with_a(obj(&g, 3));
        em(&mut g, &mut d, down);
        assert_eq!(known(&g, 3), want, "controller byte {ctl}");
    }
}

/// With no controller on any seat every mask is what the folds wrote before
/// the fact existed: owner in hand, nobody in a library, nobody added by a
/// look for a seat of its own. The reference masks are written by hand here.
#[test]
fn without_a_controller_the_masks_are_the_old_ones() {
    for ctl in 0..=SEATS {
        // `ctl` names a controller for seat 1 only when it is not seat 1 itself.
        if ctl == 2 {
            continue;
        }
        let (mut g, mut d) = game(ctl);
        for s in 0..SEATS {
            draw(&mut g, &mut d, s, u16::from(s) * 3);
            let look = Event::new(K::LookAt, 1).with_a(obj(&g, u16::from(s) * 3 + 1)).with_b(1 << s);
            em(&mut g, &mut d, look);
        }
        for s in 0..SEATS {
            let (hand, looked) = (known(&g, u16::from(s) * 3), known(&g, u16::from(s) * 3 + 1));
            let (mut want_h, mut want_l) = (1u8 << s, 1u8 << s);
            if s == 1 && ctl != 0 {
                want_h |= 1 << (ctl - 1);
                want_l |= 1 << (ctl - 1);
            }
            assert_eq!((hand, looked), (want_h, want_l), "seat {s}, controller byte {ctl}");
            assert_eq!(known(&g, u16::from(s) * 3 + 2), 0, "an untouched library card is known to nobody");
        }
    }
}

/// `CONTROLLED_BY` is journalled: rolling back past the write leaves the seat
/// uncontrolled, so a later draw is the owner's alone.
#[test]
fn the_fact_rolls_back_with_its_mark() {
    let (mut g, mut d) = game(0);
    let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let by = Event::new(K::Designate, 1)
        .with_seat(1)
        .with_c(u32::from(des::CONTROLLED_BY) | 1 << 8);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &by, &[]).unwrap();
    assert_eq!(g.seat_facts[1].ctl_by, 1);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
    assert_eq!(g.seat_facts[1].ctl_by, 0);
    draw(&mut g, &mut d, 1, 3);
    assert_eq!(known(&g, 3), 0b0010);
}
