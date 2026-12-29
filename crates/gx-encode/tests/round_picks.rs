//! CR 101.4b: a player making a choice in an APNAP round knows the choices
//! the players before them made. The seat encoding marks each listed object
//! the open round has picked, in the object's status word, so seat 2's frame
//! shows seat 1's pick. CR 101.4a: a pick the seat cannot see is no object it
//! lists, so the mark never names a hidden card. Slots and cards are invented;
//! the `Choose` frame is laid by hand, as the other encoder tests do.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::FrameKind;
use gx_core::control::choose::{self, APNAP, kind as ck};
use gx_encode::encoder::{Out, SeatEncoder};
use gx_encode::rows::Rows1;
use gx_encode::view::{Board, Object, SeatView};
use gx_state::event::emit::{frame, set_tail};
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// The "picked this round" bit of an object's status word (the facts-word
/// PICKED bit, seen through the seat encoding).
const PICKED: u16 = 1 << 15;

/// Battlefield slots 4 (seat 0's) and 5 (seat 1's), and slot 6 in seat 1's hand.
const A: u32 = 4;
const B: u32 = 5;
const HAND: u32 = 6;

fn world() -> Box<St> {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (slot, z, owner) in [
        (A, zone::battlefield(n4::N), 0u32),
        (B, zone::battlefield(n4::N), 1),
        (HAND, zone::hand(1), 1),
    ] {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((200 + slot) | owner << 24);
        assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    g
}

/// Lays an open `Choose` frame of `ckind` whose pick set holds `picked`.
fn pose(g: &mut St, ckind: u8, picked: &[u32]) {
    let r = g.regions();
    let size = choose::size(r.slots.len());
    let f = r.frames.get_mut(0..size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[offset_of!(FrameChoose, ckind)] = ckind;
    for &s in picked {
        f[FrameChoose::SIZE + s as usize / 8] |= 1 << (s % 8);
    }
    r.control.depth = 1;
    r.control.top = 0;
    r.control.used = size as u16;
}

/// The (card, picked) of every object `seat` lists, in list order.
fn marks(g: &mut St, seat: u8) -> Vec<(u16, bool)> {
    let v = SeatView::new(Board::new(&mut *g, None), seat);
    v.objects()
        .map(|o: Object| (o.card, o.status & PICKED != 0))
        .collect()
}

const ROUND: u8 = APNAP | ck::PERMANENT;

/// CR 101.4b: seat 2 sees seat 1's pick, and only that one.
#[test]
fn a_later_seat_sees_the_earlier_pick() {
    let mut g = world();
    pose(&mut g, ROUND, &[A]);
    assert_eq!(marks(&mut g, 2), vec![(204, true), (205, false)]);
}

/// CR 101.4b: the same marks reach the `rows/1` object block.
#[test]
fn the_rows_encoding_carries_the_mark() {
    let mut g = world();
    pose(&mut g, ROUND, &[B]);
    let e = Rows1;
    let s = *e.schema();
    let mut cells = vec![0i32; s.cells()];
    let mut rows = vec![0u16; s.blocks.len()];
    let v = SeatView::new(Board::new(&mut *g, None), 2);
    e.encode(
        &v,
        &mut Out {
            cells: &mut cells,
            rows: &mut rows,
        },
    )
    .expect("encodes");
    let w = usize::from(gx_encode::rows::OBJECT_W);
    let at = s.offset(2);
    let status = |i: usize| cells[at + i * w + 6];
    assert_eq!(status(0) & i32::from(PICKED), 0);
    assert_ne!(status(1) & i32::from(PICKED), 0);
}

/// CR 101.4a: a pick from a hand the seat cannot see lists no object, so
/// nothing names it; its owner sees its own pick marked.
#[test]
fn a_hidden_pick_names_no_object() {
    let mut g = world();
    pose(&mut g, ROUND, &[HAND]);
    assert_eq!(marks(&mut g, 2), vec![(204, false), (205, false)]);
    assert_eq!(
        marks(&mut g, 1),
        vec![(204, false), (205, false), (206, true)]
    );
}

/// A choice that is no APNAP round marks nothing.
#[test]
fn a_choice_that_is_no_round_marks_nothing() {
    let mut g = world();
    pose(&mut g, ck::PERMANENT, &[A]);
    assert_eq!(marks(&mut g, 2), vec![(204, false), (205, false)]);
}

/// A `Resolve` frame whose second set register holds `before`, what players picked before in a loop over the players,
/// under the `Choose` frame of a pick that names it and holds `own`.
fn pose_loop(g: &mut St, before: &[u32], own: &[u32]) {
    let r = g.regions();
    let (s, resolve) = (
        r.slots.len(),
        FrameResolve::SIZE + set_tail::SETS + 2 * r.slots.len() / 8,
    );
    let size = choose::size(s);
    let f = r
        .frames
        .get_mut(0..resolve + size)
        .expect("room for both frames");
    f.fill(0);
    let (host, top) = f.split_at_mut(resolve);
    host[frame::KIND] = FrameKind::Resolve as u8;
    host[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(resolve as u16).to_le_bytes());
    host[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    host[FrameResolve::SIZE + set_tail::K] = 2;
    top[frame::KIND] = FrameKind::Choose as u8;
    top[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    top[offset_of!(FrameChoose, ckind)] = ck::PERMANENT;
    top[offset_of!(FrameChoose, earlier)] = 2;
    for &i in before {
        host[FrameResolve::SIZE + set_tail::SETS + (s + i as usize) / 8] |= 1 << (i % 8);
    }
    for &i in own {
        top[FrameChoose::SIZE + i as usize / 8] |= 1 << (i % 8);
    }
    r.control.depth = 2;
    r.control.top = resolve as u16;
    r.control.used = (resolve + size) as u16;
}
/// CR 101.4b, 101.4a: in a loop over the players the picks before are marked too, a hidden one for its owner alone.
#[test]
fn the_picks_of_a_loop_are_marked() {
    let mut g = world();
    pose_loop(&mut g, &[A, HAND], &[B]);
    assert_eq!(marks(&mut g, 2), vec![(204, true), (205, true)]);
    assert_eq!(
        marks(&mut g, 1),
        vec![(204, true), (205, true), (206, true)]
    );
}
