//! The source of a choice that a replacement poses (CR 614.1c, 614.12, 616.1): the `Replace` frame
//! is written by hand as the engine leaves it, the entry of the replacement index likewise.

use core::mem::offset_of;

use gx_core::chosen::MARK_PENDING;
use gx_core::control::choose::kind as ck;
use gx_core::control::{FrameKind, Topic, replace, replace_size};
use gx_core::legal::{class, code};
use gx_encode::view::{Board, Pending, SeatView};
use gx_state::event::emit::{CHOSEN_TYPE_LINK, frame};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Dv, N, St, create, pending, write_frame};

fn world() -> (Box<St>, Box<Dv>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    create(&mut g, &mut d, 0, zone::battlefield(N), 0, 100);
    create(&mut g, &mut d, 1, zone::battlefield(N), 1, 101);
    create(&mut g, &mut d, 2, zone::stack(N), 0, 102);
    create(&mut g, &mut d, 3, zone::stack(N), 0, 103);
    (g, d)
}

fn obj(g: &St, slot: u16) -> ObjRef {
    g.obj(slot).expect("live")
}

/// The object in `slot` enters the battlefield, and its controller has yet to choose a creature type
/// for it: the move names the object as it is, the mark the object that the move makes (CR 400.7).
fn enters(g: &St, slot: u16, cause: Cause) -> [Event; 2] {
    let now = obj(g, slot);
    let made = ObjRef {
        slot,
        incarnation: now.incarnation + 1,
    };
    let mark = u32::from(CHOSEN_TYPE_LINK) | u32::from(MARK_PENDING) << 16;
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    [
        Event::zone_move(0, now.to_u32(), to, cause),
        Event::new(EventKind::LinkSet, 0)
            .with_a(made.to_u32())
            .with_b(mark),
    ]
}

/// A `Replace` frame at byte 0, at `stage` of `rows`; its size.
fn replace_frame(g: &mut St, stage: u16, rows: &[Event]) -> u16 {
    let size = replace_size(g.slots.len(), rows.len(), 0, 0);
    let mut b = vec![0u8; size];
    b[offset_of!(ReplaceFrame, step)] = stage as u8;
    b[offset_of!(ReplaceFrame, count)] = rows.len() as u8;
    for (i, ev) in rows.iter().enumerate() {
        let at = offset_of!(ReplaceFrame, rows) + 16 * i;
        b[at..at + 16].copy_from_slice(&ev.to_bytes());
    }
    let body = &b[frame::HEADER..];
    write_frame(g, 0, FrameKind::Replace, size, stage, frame::NONE_BELOW, body);
    size as u16
}

/// A `Choose` frame of `kind` above the `Replace` frame, which it answers; its place.
fn choose_above(g: &mut St, at: u16, kind: u8) -> u16 {
    let mut body = [0u8; FrameChoose::SIZE - frame::HEADER];
    body[offset_of!(FrameChoose, ckind) - frame::HEADER] = kind;
    write_frame(g, at, FrameKind::Choose, FrameChoose::SIZE, 0, 0, &body);
    at
}

fn source(g: &St, d: &Dv, p: &Pending<'_>) -> Option<u16> {
    use gx_view::derive::Buffer;
    let _guard = gx_alloc::check::arm();
    let v = SeatView::new(Board::from_ref(g, Some(d.view())), 0);
    v.posing_context(p).source_object
}

#[test]
fn an_entry_choice_names_the_object_that_enters() {
    let (mut g, d) = world();
    for stage in [replace::ENTRY, replace::AHEAD] {
        let rows = enters(&g, 2, Cause::Resolve);
        let top = replace_frame(&mut g, stage, &rows);
        let at = choose_above(&mut g, top, ck::TYPE);
        assert_eq!(source(&g, &d, &pending(at, Topic::Plain)), Some(2));
        assert_eq!(source(&g, &d, &pending(0, Topic::Plain)), Some(2));
        // CR 401.4: the order of cards that go into a library is no choice of that object.
        let at = choose_above(&mut g, top, ck::LIBRARY);
        assert_eq!(source(&g, &d, &pending(at, Topic::Library)), None);
    }
    // CR 111.2: a token is no object before it is created.
    let rows = enters(&g, 2, Cause::Create);
    let top = replace_frame(&mut g, replace::ENTRY, &rows);
    let at = choose_above(&mut g, top, ck::TYPE);
    assert_eq!(source(&g, &d, &pending(at, Topic::Plain)), None);
}

#[test]
fn of_two_that_enter_the_first_waiting_one_is_named_and_an_unsure_turn_names_none() {
    let (mut g, d) = world();
    let (a, b) = (enters(&g, 2, Cause::Resolve), enters(&g, 3, Cause::Resolve));
    let mut rows = [a[0], a[1], b[0], b[1]];
    replace_frame(&mut g, replace::ENTRY, &rows);
    assert_eq!(source(&g, &d, &pending(0, Topic::Plain)), Some(2));
    replace_frame(&mut g, replace::AHEAD, &rows);
    assert_eq!(source(&g, &d, &pending(0, Topic::Plain)), None);
    // The first is answered (type 7): the second is asked.
    rows[1] = rows[1].with_b(u32::from(CHOSEN_TYPE_LINK) | 7 << 16);
    for stage in [replace::ENTRY, replace::AHEAD] {
        replace_frame(&mut g, stage, &rows);
        assert_eq!(source(&g, &d, &pending(0, Topic::Plain)), Some(3));
    }
}

#[test]
fn a_choice_of_replacements_names_their_one_source() {
    let (mut g, mut d) = world();
    for (i, slot) in [(4usize, 1u16), (5, 1), (6, 0)] {
        let o = obj(&g, slot).to_u32();
        d.repl_index[16 * i..16 * i + 4].copy_from_slice(&o.to_le_bytes());
    }
    let mv = enters(&g, 2, Cause::Resolve)[0];
    replace_frame(&mut g, replace::CHOOSE, &[mv]);
    let pick = |i: u32| code(class::CHOOSE, i);
    let ask = |codes: &[u32]| {
        let p = Pending {
            codes,
            ..pending(0, Topic::Replacement)
        };
        source(&g, &d, &p)
    };
    let decline = u32::from(gx_core::replace::DECLINE);
    // "You may ... instead", and two of one source.
    assert_eq!(ask(&[pick(4), pick(decline | 4)]), Some(1));
    assert_eq!(ask(&[pick(4), pick(5)]), Some(1));
    // CR 616.1: of two sources neither poses it. CR 616.1e: its own option is the entering object's.
    assert_eq!(ask(&[pick(4), pick(6)]), None);
    assert_eq!(ask(&[pick(u32::from(gx_core::replace::OWN_ENTRY))]), Some(2));
}
