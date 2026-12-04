//! [`SeatView::object_at`] is [`SeatView::objects`] read by position: the
//! zone offset table says which listed zone holds position `at`, so one zone
//! header read replaces walking the list. On a board whose listed zones hold
//! an empty zone between two filled ones (the stack and exile between the
//! battlefield and the command zone; one graveyard between two filled ones),
//! every position below the object count and every position above it must
//! come back exactly as `objects().nth` gives it, for every viewing seat.

gx_alloc::install!();

use gx_encode::view::{Board, SeatView};
use gx_state::event::Event;
use gx_state::event::emit;
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

struct World {
    g: Box<St>,
    d: Box<Dv>,
}

impl World {
    fn new() -> Self {
        World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        }
    }

    /// Creates card `card` owned by `owner` in slot `slot`, at the bottom
    /// of zone `z`.
    fn put(&mut self, slot: u32, z: u8, owner: u8, card: u32) {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card | u32::from(owner) << 24);
        assert!(emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).is_ok());
    }

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }
}

/// A board whose listed zones, in list order for seat 0's view, are:
/// battlefield (3 objects), stack (empty), exile (empty), command (1),
/// graveyard 0 (2), graveyard 1 (empty), graveyard 2 (1), graveyard 3
/// (empty), hand (2). The empty zones sit between filled ones both ways a
/// view can see one: the stack and exile between the battlefield and the
/// command zone, and one seat's graveyard between two other seats'.
fn board() -> World {
    let mut w = World::new();
    for i in 0..3 {
        w.put(i, zone::battlefield(N), (i % N as u32) as u8, 100 + i);
    }
    w.put(10, zone::command(N), 0, 200);
    w.put(20, zone::graveyard(0), 0, 300);
    w.put(21, zone::graveyard(0), 0, 301);
    w.put(22, zone::graveyard(2), 2, 302);
    w.put(30, zone::hand(0), 0, 400);
    w.put(31, zone::hand(0), 0, 401);
    w
}

/// Every position of the list is the same object `object_at` names, and no
/// position past the end is.
#[test]
fn every_position_is_the_one_the_list_holds() {
    let mut w = board();
    for seat in 0..N as u8 {
        let v = w.view(seat);
        let count = v.object_count();
        assert!(count > 0, "seat {seat} lists nothing");
        for at in 0..=(count + 2) {
            let want = v.objects().nth(at);
            assert_eq!(
                v.object_at(at as u16),
                want,
                "seat {seat}, position {at} of {count}"
            );
        }
        for at in count..count + 3 {
            assert_eq!(v.object_at(at as u16), None, "seat {seat} past the end");
        }
    }
}

/// The empty zones between filled ones are skipped, never named: the stack
/// and the exile come back from no position, and the position a zone's
/// offset table entry names is the first object of that zone.
#[test]
fn an_empty_zone_owns_no_position() {
    let mut w = board();
    let v = w.view(0);
    let places: Vec<_> = v.objects().map(|o| o.place).collect();
    assert!(
        !places.contains(&gx_encode::view::Place::Stack)
            && !places.contains(&gx_encode::view::Place::Exile),
        "the stack and exile are empty: {places:?}"
    );
    // The battlefield's three objects are first, the command zone's next:
    // the two empty zones between them take no position.
    let ats: Vec<u16> = (0..v.object_count() as u16)
        .map(|at| v.object_at(at).expect("listed").at)
        .collect();
    assert_eq!(ats, (0..v.object_count() as u16).collect::<Vec<_>>());
}

/// A view with nothing listed answers `None` at the first position.
#[test]
fn an_empty_board_lists_nothing() {
    let mut w = World::new();
    let v = w.view(1);
    assert_eq!(v.object_count(), 0);
    assert_eq!(v.object_at(0), None);
    assert_eq!(v.object_at(1), None);
}
