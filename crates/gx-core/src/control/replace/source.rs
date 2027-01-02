//! `gx-core::control::replace::source`: whose choice an open `Replace` frame poses, read from the
//! frame bytes alone for a client or an encoder (nothing in the engine calls it).
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md).

use gx_state::event::{Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone::Cause;
use gx_view::repl_index::ReplIndex;

use super::decode::Frame;
use super::{AHEAD, CHOOSE, ENTRY, FrameRef, Off, entry, packed};
use crate::legal::{arg_of, class, class_of};
use crate::replace::{DECLINE, OWN_ENTRY};

/// The entry of `idx` that action `action` of a CR 616.1 choice applies or declines. `None` for an
/// action that names no entry: the entering permanent's own option (CR 616.1e), or no choice at all.
pub fn offered(idx: &ReplIndex<'_>, action: u32) -> Option<ReplEntry> {
    let i = arg_of(action) as u16 & !DECLINE;
    (class_of(action) == class::CHOOSE && i != OWN_ENTRY).then(|| idx.entry(usize::from(i)))
}

/// The object whose entry the `Replace` frame `f` asks about (CR 614.1c, 614.12, 616.1e), as it is
/// now, before it moves; `frames` and `slots` are the store's frame bytes and slot count. `None` for
/// a token, which is no object yet (CR 111.2), for the order of cards that go into a library
/// (CR 401.4), for a frame that asks nothing of the kind, and when objects of several players wait
/// for an answer before phase 1, whose turn the frame alone does not say (CR 101.4).
pub fn entering(frames: &[u8], slots: usize, f: FrameRef) -> Option<ObjRef> {
    let o = Off::at(slots);
    let frame = Frame::new(frames, f).ok()?;
    let cursor = usize::from(frame.u16_at(o.cursor()).ok()?);
    let (mut at, mut asked, mut several) = (None, None, false);
    let stage = u16::from(frame.u8_at(o.step()).ok()?);
    match stage {
        CHOOSE => at = Some(nth(&frame, &o, cursor)?),
        ENTRY => asked = nth(&frame, &o, waits(frames, slots, f)?.2),
        AHEAD => each(&frame, &o, |_, ev| {
            if entry::asks(&ev, false).is_some() {
                let first = *asked.get_or_insert(ev);
                several |= first.a != ev.a;
            }
            true
        })?,
        _ => return None,
    }
    if several {
        return None;
    }
    if let Some(mark) = asked {
        if crate::act::placed::is(&mark) {
            return None;
        }
        // The mark names the object its move makes: the move before it names what moves (CR 400.7).
        let slot = ObjRef::from_u32(mark.a).slot;
        let mut own = mark;
        each(&frame, &o, |_, ev| {
            if ev == mark {
                return false;
            }
            if ev.kind == K::ZoneMove as u8 && ObjRef::from_u32(ev.a).slot == slot {
                own = ev;
            }
            true
        })?;
        at = Some(own);
    }
    at.filter(|ev| (ev.kind, ev.cause) != (K::ZoneMove as u8, Cause::Create as u8))
        .filter(|ev| stage != CHOOSE || ev.kind == K::ZoneMove as u8)
        .map(|ev| ObjRef::from_u32(ev.a))
}

/// The offsets and row count of the `Replace` frame `f`, and its first row that waits for an answer.
pub(super) fn waits(frames: &[u8], slots: usize, f: FrameRef) -> Option<(Off, usize, usize)> {
    let o = Off::at(slots);
    let frame = Frame::new(frames, f).ok()?;
    let mut row = None;
    each(&frame, &o, |i, ev| {
        row = entry::asks(&ev, false).map(|_| i);
        row.is_none()
    })?;
    let k = usize::from(frame.u16_at(o.count()).ok()?);
    Some((o, k, row?))
}

/// Row `i` of `frame`, packed or not.
fn nth(frame: &Frame<'_>, o: &Off, i: usize) -> Option<Event> {
    let mut out = None;
    each(frame, o, |n, ev| {
        out = (n == i).then_some(ev);
        out.is_none()
    })?;
    out
}

/// Runs `see` on every row of `frame`, packed or not, until it answers false; `None` for a bad frame.
fn each(frame: &Frame<'_>, o: &Off, mut see: impl FnMut(usize, Event) -> bool) -> Option<()> {
    if frame.packed() {
        return packed::each_row(frame, o, see).ok();
    }
    let k = usize::from(frame.u16_at(o.count()).ok()?);
    for (i, b) in frame.rows(o.rows(), k).ok()?.iter().enumerate() {
        if !see(i, Event::from_bytes(b)) {
            break;
        }
    }
    Some(())
}
