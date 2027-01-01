//! `gx-core::control::replace::packed`: a `Replace` frame whose rows do not fit as they are.
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md) ("Data", "Packed rows").
//!
//! Many tokens that each ask something as they enter (CR 614.1c, 614.12) stage rows that differ in a few
//! bytes. When the plain frame, or the question above it, has no room on the control stack, the
//! batch is written again with [`PACKED`] in its header: after the fixed fields come a head, the
//! *window* (the rows of the object asked about, plain, so an answer is written in place) and one record
//! for each other row: how many records back the row it is like stands (0: like none), a bit for each byte that
//! differs, and those bytes. No record is like a row of the window, which an answer may change. The
//! runs and the payload follow as in the plain frame. A batch that fits is never written so.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, FrameKind, FrameRef, GameStore, Push, StepError, push_frame, replace_run};
use super::decode::Frame;
use super::{AHEAD, CHOOSE, MAX_BODY, Off, put};
use crate::act;
use crate::replace as repl;

/// Header flag of a `Replace` frame: its rows are packed.
pub(super) const PACKED: u8 = 1;

/// The head: the window's first row, its rows, the asked row's place in it and the records' bytes.
const HEAD: usize = 8;
/// The farthest record a record may be like.
const BACK: usize = 15;
/// A record's bytes before the changed ones: the distance and the bits.
const FIXED: usize = 3;

type Row = [u8; 16];

/// Whether `f` holds packed rows.
#[inline(always)]
pub(super) const fn is(f: FrameRef) -> bool {
    f.flags != 0
}

/// The parts of a packed frame, checked against its size.
struct Parts<'a> {
    first: usize,
    asked: usize,
    window: &'a [Row],
    records: &'a [u8],
    /// Offset of the first run.
    runs: usize,
}

fn parts<'a>(frame: &Frame<'a>, o: &Off) -> Result<Parts<'a>, StepError> {
    let bad = StepError::BadFrame(frame.at());
    let at = o.rows();
    let word = |i: usize| frame.u16_at(at + 2 * i).map(usize::from);
    let (first, w, asked, len) = (word(0)?, word(1)?, word(2)?, word(3)?);
    let k = usize::from(frame.u16_at(o.count())?);
    // A form this engine does not know is refused, not read as another.
    if frame.flags() != PACKED {
        return Err(bad);
    }
    let window = frame.rows(at + HEAD, w)?;
    let records = frame.bytes(at + HEAD + 16 * w, len.next_multiple_of(8))?;
    let (records, pad) = records.split_at_checked(len).ok_or(bad)?;
    if asked >= w || first + w > k || pad.iter().any(|&b| b != 0) {
        return Err(bad);
    }
    Ok(Parts {
        first,
        asked,
        window,
        records,
        runs: at + HEAD + 16 * w + len.next_multiple_of(8),
    })
}

/// The rows of a packed frame in order; `None` from [`Reader::next_row`] is a malformed record.
struct Reader<'a> {
    parts: Parts<'a>,
    /// The row read next, and the record.
    i: usize,
    j: usize,
    last: [Row; BACK + 1],
}

impl<'a> Reader<'a> {
    fn new(parts: Parts<'a>) -> Self {
        Self {
            parts,
            i: 0,
            j: 0,
            last: [[0; 16]; BACK + 1],
        }
    }

    fn next_row(&mut self) -> Option<Row> {
        let i = self.i;
        self.i += 1;
        if let Some(r) = i
            .checked_sub(self.parts.first)
            .and_then(|i| self.parts.window.get(i))
        {
            return Some(*r);
        }
        let (&[back, lo, hi], rest) = self.parts.records.split_first_chunk::<FIXED>()?;
        let back = usize::from(back);
        if back > self.j.min(BACK) {
            return None;
        }
        let mut row = match back {
            0 => [0; 16],
            _ => *self.last.get((self.j - back) % (BACK + 1))?,
        };
        let bits = u16::from_le_bytes([lo, hi]);
        let (new, rest) = rest.split_at_checked(bits.count_ones() as usize)?;
        let changed = row
            .iter_mut()
            .enumerate()
            .filter(|(b, _)| bits >> b & 1 != 0);
        for ((_, x), &v) in changed.zip(new) {
            // A byte named as changed that is the same is no record this engine writes.
            if *x == v {
                return None;
            }
            *x = v;
        }
        *self.last.get_mut(self.j % (BACK + 1))? = row;
        self.j += 1;
        self.parts.records = rest;
        Some(row)
    }
}

/// The offset of the first run of `frame`, a packed one.
#[cold]
#[inline(never)]
pub(super) fn runs_at(frame: &Frame<'_>, o: &Off) -> Result<usize, StepError> {
    parts(frame, o).map(|p| p.runs)
}

/// Runs `each` on every row of `frame`, a packed one, until it answers false.
/// A record that is not whole, or one too many, is a bad frame.
pub(super) fn each_row(
    frame: &Frame<'_>,
    o: &Off,
    mut each: impl FnMut(usize, Event) -> bool,
) -> Result<(), StepError> {
    let bad = StepError::BadFrame(frame.at());
    let k = usize::from(frame.u16_at(o.count())?);
    let mut rows = Reader::new(parts(frame, o)?);
    for i in 0..k {
        let row = rows.next_row().ok_or(bad)?;
        if !each(i, Event::from_bytes(&row)) {
            return Ok(());
        }
    }
    if rows.parts.records.is_empty() {
        Ok(())
    } else {
        Err(bad)
    }
}

/// Pushes the `k` rows of `frame`, a packed one, onto `rows`.
#[cold]
#[inline(never)]
pub(super) fn load(
    frame: &Frame<'_>,
    o: &Off,
    k: usize,
    rows: &mut repl::Rows<'_>,
) -> Result<(), StepError> {
    each_row(frame, o, |_, ev| rows.push(ev).is_ok())?;
    if rows.n != k {
        return Err(StepError::BadFrame(frame.at()));
    }
    // Engine point (CR 614.12a, wrong): one token of many is lost at the question.
    rows.n -= usize::from(gx_state::mutant::on("packed-row-dropped"));
    Ok(())
}

/// Row `i` of the packed frame `f`; the zero row when there is none.
#[cold]
#[inline(never)]
pub(super) fn row<G: EmitStore + ?Sized>(g: &mut G, f: FrameRef, o: &Off, i: usize) -> Event {
    let mut out = Event::ZERO;
    let Ok(frame) = Frame::new(g.regions().frames, f) else {
        return out;
    };
    if let Ok(p) = parts(&frame, o)
        && let Some(r) = i.checked_sub(p.first).and_then(|i| p.window.get(i))
    {
        return Event::from_bytes(r);
    }
    let read = each_row(&frame, o, |n, ev| {
        if n == i {
            out = ev;
        }
        n != i
    });
    if read.is_ok() { out } else { Event::ZERO }
}

/// Row `i` of `f`, packed or not.
pub(super) fn any_row<G: EmitStore>(g: &mut G, f: FrameRef, o: &Off, i: usize) -> Event {
    if is(f) {
        return row(g, f, o, i);
    }
    let read = Frame::new(g.regions().frames, f)
        .and_then(|frame| Ok(frame.rows(o.rows(), i + 1)?.get(i).map(Event::from_bytes)));
    read.ok().flatten().unwrap_or(Event::ZERO)
}

/// The first row of the packed frame `f` that `find` answers for, and the answer.
#[cold]
#[inline(never)]
pub(super) fn first<G: EmitStore>(
    g: &mut G,
    f: FrameRef,
    o: &Off,
    find: impl Fn(&Event) -> Option<u16>,
) -> Option<(usize, u16)> {
    let mut out = None;
    let frame = Frame::new(g.regions().frames, f).ok()?;
    let read = each_row(&frame, o, |i, ev| {
        out = find(&ev).map(|link| (i, link));
        out.is_none()
    });
    out.filter(|_| read.is_ok())
}

/// The offset in the packed frame `f` of its payload.
pub(super) fn pay_at<G: EmitStore>(g: &mut G, f: FrameRef, o: &Off) -> Option<usize> {
    let frame = Frame::new(g.regions().frames, f).ok()?;
    let k = usize::from(frame.u16_at(o.count()).ok()?);
    let (runs, m, _) = super::decode::tail(&frame, o, k).ok()?;
    Some(runs + m * replace_run(o.s))
}

/// The offset in the frame bytes of row `i` of `f`, for an answer to write: of a packed frame, a row of the window.
#[inline]
pub(super) fn spot<G: EmitStore>(
    g: &mut G,
    f: FrameRef,
    o: &Off,
    i: usize,
) -> Result<usize, StepError> {
    if !is(f) {
        return Ok(f.at as usize + o.rows() + 16 * i);
    }
    let p = parts(&Frame::new(g.regions().frames, f)?, o)?;
    i.checked_sub(p.first)
        .filter(|&n| n < p.window.len())
        .map(|n| usize::from(f.at) + o.rows() + HEAD + 16 * n)
        .ok_or(StepError::BadFrame(f.at))
}

/// Whether the window of the packed frame `f` holds the object row `row` names, the one asked about now.
pub(super) fn holds<G: EmitStore>(g: &mut G, f: FrameRef, row: usize) -> bool {
    let o = &Off::at(G::SLOTS);
    let me = slot(&self::row(g, f, o, row));
    let Ok(p) = Frame::new(g.regions().frames, f).and_then(|frame| parts(&frame, o)) else {
        return false;
    };
    row.checked_sub(p.first).is_some_and(|i| i < p.window.len())
        && p.window
            .get(p.asked)
            .is_some_and(|r| slot(&Event::from_bytes(r)) == me)
}

fn slot(ev: &Event) -> u16 {
    ObjRef::from_u32(ev.a).slot
}

/// The row of the mark that a frame of `rows` asks, as [`super::entry::pending_mark`] reads it from the frame.
/// `ahead` is the cursor of a frame at the `AHEAD` stage.
fn waiting<G: EmitStore>(g: &mut G, rows: &[Event], ahead: Option<usize>) -> Option<usize> {
    let first = (rows.iter()).position(|ev| super::entry::asks(ev, false).is_some());
    let Some(cursor) = ahead else {
        return first;
    };
    let asked = super::entry::turns::open(g, rows, cursor)?;
    let any = first.filter(|&i| i < asked);
    let mut seat = |i: usize| act::entering::chosen::chooser_in(g, rows, i, rows.get(i)?.a);
    Some(
        any.filter(|&i| super::entry::turn_first(seat(i), seat(asked)))
            .unwrap_or(asked),
    )
}

/// The rows plain in the frame, as (first, rows, asked): from the move that makes the object `asked` names to the
/// last counter or mark of it.
fn window<G: EmitStore>(
    g: &mut G,
    rows: &[Event],
    (step, cursor): (u16, usize),
) -> (usize, usize, usize) {
    let asked = if step == CHOOSE {
        cursor
    } else {
        waiting(g, rows, (step == AHEAD).then_some(cursor))
            .or_else(|| super::asked(step, rows, cursor))
            .unwrap_or(0)
    };
    let Some(me) = rows.get(asked).map(slot) else {
        return (0, 0, 0);
    };
    let of = |ev: &Event, k: K| ev.event_kind() == Some(k) && slot(ev) == me;
    let first = (0..=asked)
        .rev()
        .find(|&i| rows.get(i).is_some_and(|ev| of(ev, K::ZoneMove)))
        .unwrap_or(asked);
    let last = (asked..rows.len()).rev().find(|&i| {
        rows.get(i).is_some_and(|ev| {
            of(ev, K::AddCounters) || act::entering::chosen::link_of(ev).is_some() && slot(ev) == me
        })
    });
    (first, last.unwrap_or(asked) + 1 - first, asked - first)
}

/// Writes the records of `rows` but those of the window (`first`, `w`) into `out`; `None` when they do not fit.
fn write(rows: &[Row], (first, w): (usize, usize), out: &mut [u8]) -> Option<usize> {
    let mut last = [[0u8; 16]; BACK + 1];
    let (mut at, mut j) = (0, 0);
    for (i, row) in rows.iter().enumerate() {
        if (first..first + w).contains(&i) {
            continue;
        }
        let bits = |like: &Row| {
            let same = like.iter().zip(row).enumerate();
            same.fold(0u16, |m, (b, (x, y))| m | u16::from(x != y) << b)
        };
        let mut best = (0u8, bits(&[0; 16]));
        for back in 1..=j.min(BACK) {
            let m = bits(last.get((j - back) % (BACK + 1))?);
            if m.count_ones() < best.1.count_ones() {
                best = (back as u8, m);
            }
        }
        let [lo, hi] = best.1.to_le_bytes();
        out.get_mut(at..at + FIXED)?
            .copy_from_slice(&[best.0, lo, hi]);
        at += FIXED;
        for (_, &v) in row.iter().enumerate().filter(|(b, _)| best.1 >> b & 1 != 0) {
            *out.get_mut(at)? = v;
            at += 1;
        }
        *last.get_mut(j % (BACK + 1))? = *row;
        j += 1;
    }
    Some(at)
}

/// Whether `r` says that the control stack has no room.
#[inline(always)]
pub(super) const fn no_room(r: &Result<u16, StepError>) -> bool {
    matches!(
        r,
        Err(StepError::Stall(CapacityExceeded {
            what: Capacity::Frames,
            ..
        }))
    )
}

/// Pushes the batch of the plain frame body `plain` (rows `rows`, stage and cursor `at`) with its rows packed.
#[cold]
#[inline(never)]
pub(super) fn push<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    rows: &[Event],
    at: (u16, usize),
    plain: &[u8],
) -> Result<u16, StepError> {
    let full = StepError::Stall(CapacityExceeded {
        what: Capacity::Frames,
        need: plain.len() as u32,
        free: MAX_BODY as u32,
    });
    let (head, rest) = plain
        .split_at_checked(Off::at(G::SLOTS).rows() - 8)
        .ok_or(full)?;
    let (image, tail) = rest.split_at_checked(16 * rows.len()).ok_or(full)?;
    let image = image.as_chunks::<16>().0;
    let (first, w, asked) = window(g, rows, at);
    let mut records = [0u8; MAX_BODY];
    let n = write(image, (first, w), &mut records).ok_or(full)?;
    let mut body = [0u8; MAX_BODY];
    let mut size = 0;
    let mut add = |bytes: &[u8]| {
        put(&mut body, size, bytes);
        size += bytes.len();
    };
    add(head);
    for v in [first, w, asked, n] {
        add(&(v as u16).to_le_bytes());
    }
    for row in image.iter().skip(first).take(w) {
        add(row);
    }
    add(records.get(..n.next_multiple_of(8)).ok_or(full)?);
    add(tail);
    let push = Push {
        kind: FrameKind::Replace,
        size: size + 8,
        pc: at.0,
        flags: PACKED,
    };
    let mut words = [0u16; MAX_BODY.div_ceil(2)];
    let body = body.get(..size).ok_or(full)?;
    push_frame::<J, L, G>(g, d, log, &mut words, push, body)
}

/// Checks the whole of a packed frame before anything is asked about it.
#[cold]
#[inline(never)]
pub(super) fn check<G: EmitStore>(g: &mut G, f: FrameRef) -> Result<(), StepError> {
    let frame = Frame::new(g.regions().frames, f)?;
    let o = Off::at(G::SLOTS);
    let k = usize::from(frame.u16_at(o.count())?);
    super::decode::tail(&frame, &o, k)?;
    each_row(&frame, &o, |_, _| true)
}

/// Poses the question `spec` of the `Replace` frame `f`; when the control stack has no room for it above the plain
/// frame, the batch is packed first.
#[inline]
pub(super) fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    spec: &super::choose::Spec,
) -> Result<u16, StepError> {
    let r = super::choose::push(cx, spec);
    if is(f) || !no_room(&r) {
        return r;
    }
    again(cx, f, true)?;
    super::choose::push(cx, spec)
}

/// Pops the `Replace` frame `f` and suspends its batch again at the same stage and row: with `pack`, as a
/// question above it had no room, packed; else as it fits.
#[cold]
#[inline(never)]
pub(super) fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pack: bool,
) -> Result<(), StepError> {
    let e = |e| super::step_error(act::ActError::Replace(e), f);
    let mut rows = repl::take_rows(&mut cx.env.derive.work).map_err(e)?;
    let out =
        super::load(cx, f, &mut rows).and_then(|at| super::entry::put_back(cx, f, &rows, at, pack));
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}
