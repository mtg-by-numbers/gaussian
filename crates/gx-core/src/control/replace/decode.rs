//! Slice-based decoder for a suspended `Replace` frame (#464).
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md)
//! ("Data", "Replace frame step"),
//! [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! Borrows `cx.g.regions().frames` once at `f.at..f.at + f.size` per [`load`]
//! and decodes every header field, staged row, E-bit applied set, run, and
//! payload word directly from that slice, returning [`StepError::BadFrame`] on
//! any out-of-bounds read or malformed layout.

use gx_state::event::emit::patch::{PATCH_WORDS, patch_body_from_words, patch_row};
use gx_state::event::emit::{RECORD_WORDS, record_from_words, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, Bits};

use super::super::{Ctx, FrameRef, GameStore, StepError, replace_run, replace_size};
use super::{MAX_PAY, MAX_RUNS, Off, RUN_LEN, RUN_SET, packed, stall};
use crate::act::entering::{changed, made_ref_in};
use crate::replace::Rows;

/// One borrowed slice of a `Replace` frame (`f.at..f.at + f.size`).
pub(super) struct Frame<'a> {
    at: u16,
    flags: u8,
    bytes: &'a [u8],
}

impl<'a> Frame<'a> {
    /// Slices `frames` to the span of `f`, failing with [`StepError::BadFrame`]
    /// if the span does not fit inside `frames`.
    pub(super) fn new(frames: &'a [u8], f: FrameRef) -> Result<Self, StepError> {
        let start = usize::from(f.at);
        let end = start + usize::from(f.size);
        let bytes = frames.get(start..end).ok_or(StepError::BadFrame(f.at))?;
        Ok(Self {
            at: f.at,
            flags: f.flags,
            bytes,
        })
    }

    pub(super) const fn at(&self) -> u16 {
        self.at
    }

    pub(super) const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether the rows are not plain. The readers of packed rows refuse a form they do not know.
    #[inline(always)]
    pub(super) const fn packed(&self) -> bool {
        self.flags != 0
    }

    pub(super) const fn flags(&self) -> u8 {
        self.flags
    }

    pub(super) fn bytes(&self, off: usize, len: usize) -> Result<&'a [u8], StepError> {
        self.slice(off, len)
    }

    fn slice(&self, off: usize, len: usize) -> Result<&'a [u8], StepError> {
        let end = off.checked_add(len).ok_or(StepError::BadFrame(self.at))?;
        self.bytes.get(off..end).ok_or(StepError::BadFrame(self.at))
    }

    pub(super) fn u8_at(&self, off: usize) -> Result<u8, StepError> {
        self.bytes
            .get(off)
            .copied()
            .ok_or(StepError::BadFrame(self.at))
    }

    pub(super) fn u16_at(&self, off: usize) -> Result<u16, StepError> {
        let b: [u8; 2] = self
            .slice(off, 2)?
            .try_into()
            .map_err(|_| StepError::BadFrame(self.at))?;
        Ok(u16::from_le_bytes(b))
    }

    /// `k` consecutive 16-byte staged event rows starting at `off`.
    pub(super) fn rows(&self, off: usize, k: usize) -> Result<&'a [[u8; 16]], StepError> {
        let len = k.checked_mul(16).ok_or(StepError::BadFrame(self.at))?;
        let (chunks, _) = self.slice(off, len)?.as_chunks::<16>();
        Ok(chunks)
    }

    /// An E-bit set of `nbytes` little-endian bytes starting at `off`.
    #[inline]
    pub(super) fn set(&self, off: usize, nbytes: usize) -> Result<Bits, StepError> {
        Ok(repl_index::from_bytes(self.slice(off, nbytes)?))
    }

    /// A waiting run's applied set at `off` (CR 614.5, 616.1f). Engine point
    /// (CR 614.5): it loads empty, so a replacement applies again to an event
    /// it already modified.
    pub(super) fn run_set(&self, off: usize, nbytes: usize) -> Result<Bits, StepError> {
        if gx_state::mutant::on("loaded-runs-lose-applied-sets") {
            return Ok(repl_index::EMPTY);
        }
        self.set(off, nbytes)
    }

    /// `n` consecutive 2-byte little-endian payload words starting at `off`.
    pub(super) fn words(&self, off: usize, n: usize) -> Result<&'a [[u8; 2]], StepError> {
        let len = n.checked_mul(2).ok_or(StepError::BadFrame(self.at))?;
        let (chunks, _) = self.slice(off, len)?.as_chunks::<2>();
        Ok(chunks)
    }
}

/// Copies the frame's `p` payload words at `off` (each `Shuffle` order and
/// each `ShieldAdd` record) to the front of `Scratch`'s payload staging,
/// where its `Shuffle` rows' rebased `c` and `ShieldAdd` rows' rebased `a`
/// find them.
fn load_payload(
    frame: &Frame<'_>,
    off: usize,
    p: usize,
    staging: &mut [u16],
) -> Result<(), StepError> {
    if p == 0 {
        return Ok(());
    }
    if staging.len() < p {
        return Err(stall(p, staging.len()));
    }
    for (dst, &b) in staging.iter_mut().zip(frame.words(off, p)?) {
        *dst = u16::from_le_bytes(b);
    }
    Ok(())
}

/// Gives each `PatchAdd` row that does not say its patch the short form of its record in the
/// frame's `p` payload words at `off` ([`patch_row`]). A frame saved by a build from before the
/// row had one holds 0 there, and what reads the batch as its tokens enter would find no copy
/// exception (CR 614.12, 707.9b).
#[cold]
#[inline(never)]
pub(super) fn name_patches(
    frame: &Frame<'_>,
    (off, p): (usize, usize),
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let n = rows.n;
    let unnamed = |e: &&mut Event| e.kind == K::PatchAdd as u8 && e.b == 0;
    for ev in rows.ev.iter_mut().take(n).filter(unnamed) {
        let at = ev.a as usize;
        if at + PATCH_WORDS > p {
            return Err(StepError::BadFrame(frame.at()));
        }
        let mut words = [0u16; PATCH_WORDS];
        for (w, &b) in words
            .iter_mut()
            .zip(frame.words(off + 2 * at, PATCH_WORDS)?)
        {
            *w = u16::from_le_bytes(b);
        }
        if let Some(body) = patch_body_from_words(&words) {
            ev.b = patch_row(&body);
        }
    }
    Ok(())
}

/// The offset of the first run of `frame`, which has `k` rows, its runs and its payload words, the frame's size checked against them.
#[inline(always)]
pub(super) fn tail(
    frame: &Frame<'_>,
    o: &Off,
    k: usize,
) -> Result<(usize, usize, usize), StepError> {
    let m = usize::from(frame.u8_at(o.runs())?);
    let p = usize::from(frame.u16_at(o.pay())?);
    let (runs, size) = if frame.packed() {
        let runs = packed::runs_at(frame, o)?;
        (runs, replace_size(o.s, 0, m, p) - o.rows() + runs)
    } else {
        (o.run(k, 0), replace_size(o.s, k, m, p))
    };
    if frame.len() != size || m > MAX_RUNS || p > MAX_PAY {
        return Err(StepError::BadFrame(frame.at()));
    }
    Ok((runs, m, p))
}

/// Pushes the frame's `k` rows onto `rows`.
#[inline(always)]
pub(super) fn load_rows(
    frame: &Frame<'_>,
    o: &Off,
    k: usize,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let bad = StepError::BadFrame(frame.at());
    if frame.packed() {
        return packed::load(frame, o, k, rows);
    }
    for b in frame.rows(o.rows(), k)? {
        rows.push(Event::from_bytes(b)).map_err(|_| bad)?;
    }
    Ok(())
}

/// Expands sharing entering `CeAdd` rows (`ev.a < hi`) with their preceding move's `scope`.
#[cold]
#[inline(never)]
fn expand_entering_ce(
    at: u16,
    slots: &[Slot],
    rows: &mut Rows<'_>,
    staging: &mut [u16],
    p: usize,
) -> Result<(), StepError> {
    let (bad, cap) = (StepError::BadFrame(at), staging.len());
    let (mut hi, mut end, mut last_mv) = (0usize, p, None);
    for ev in rows.ev.iter_mut().take(rows.n) {
        if ev.kind == K::ZoneMove as u8 {
            last_mv = Some(*ev);
        } else if ev.kind == K::CeAdd as u8 && changed::is(ev) && !changed::is_made(ev) {
            let a = ev.a as usize;
            let a_end = a.checked_add(RECORD_WORDS).filter(|&e| e <= p).ok_or(bad)?;
            if a >= hi {
                hi = a_end;
                continue;
            }
            let mv = last_mv.ok_or(bad)?;
            let mut rec = staging
                .get(a..a_end)
                .and_then(record_from_words)
                .ok_or(bad)?;
            let next = end
                .checked_add(RECORD_WORDS)
                .ok_or(stall(usize::MAX, cap))?;
            rec.scope = made_ref_in(slots, &mv, usize::from(ObjRef::from_u32(mv.a).slot));
            record_to_words(&rec, staging.get_mut(end..next).ok_or(stall(next, cap))?);
            *ev = ev.with_a(end as u32);
            end = next;
        }
    }
    Ok(())
}

/// Reads the frame's runs back into `rows`: each must lie after the cursor,
/// inside the rows, ascending and disjoint, or the frame is bad.
#[inline]
fn load_runs(
    frame: &Frame<'_>,
    o: &Off,
    slots: &[Slot],
    rows: &mut Rows<'_>,
    cursor: usize,
    staging: &mut [u16],
) -> Result<(), StepError> {
    let k = rows.n;
    let (runs, m, p) = tail(frame, o, k)?;
    load_payload(frame, runs + m * replace_run(o.s), p, staging)?;
    if p != 0 {
        if rows
            .rows()
            .iter()
            .any(|e| e.kind == K::CeAdd as u8 && changed::is(e))
        {
            expand_entering_ce(frame.at(), slots, rows, staging, p)?;
        }
        name_patches(frame, (runs + m * replace_run(o.s), p), rows)?;
    }
    let mut next = cursor + 1;
    for j in 0..m {
        let at = runs + j * replace_run(o.s);
        let first = usize::from(frame.u16_at(at)?);
        let len = usize::from(frame.u16_at(at + RUN_LEN)?);
        if first < next || len == 0 || first + len > k {
            return Err(StepError::BadFrame(frame.at()));
        }
        let set = frame.run_set(at + RUN_SET, o.sets)?;
        for i in first..first + len {
            rows.set_applied(i, set)
                .map_err(|_| StepError::BadFrame(frame.at()))?;
        }
        next = first + len;
    }
    Ok(())
}

/// The row frame `f` with `rows` and `cursor` has its applied set for: `cursor` itself, but for a
/// read-ahead-stage frame that saved a place ([`super::asked`]). The number of rows when it asks about none:
/// the last row was a token that isn't made ([`super::entry::turns::unmade`]).
#[inline(always)]
pub(super) fn asked_row(f: FrameRef, rows: &Rows<'_>, cursor: usize) -> Result<usize, StepError> {
    if f.pc == super::AHEAD && cursor > 0 {
        return asked_ahead(f, rows, cursor);
    }
    if cursor >= rows.n && (rows.n != 0 || !matches!(f.pc, super::ENTRY | super::AHEAD)) {
        return Err(StepError::BadFrame(f.at));
    }
    Ok(cursor)
}

/// Gives the row the frame asks about its applied set, when it asks about one.
#[inline(always)]
pub(super) fn set_asked(
    f: FrameRef,
    rows: &mut Rows<'_>,
    row: usize,
    applied: Bits,
) -> Result<(), StepError> {
    if row == rows.n {
        return Ok(());
    }
    rows.set_applied(row, applied)
        .map_err(|_| StepError::BadFrame(f.at))
}

#[cold]
#[inline(never)]
fn asked_ahead(f: FrameRef, rows: &Rows<'_>, cursor: usize) -> Result<usize, StepError> {
    let past = super::entry::turns::past(cursor, rows.n).then_some(rows.n);
    (super::asked(f.pc, rows.rows(), cursor).or(past)).ok_or(StepError::BadFrame(f.at))
}

fn decode_into<G: EmitStore + ?Sized>(
    frames: &[u8],
    slots: &[Slot],
    f: FrameRef,
    rows: &mut Rows<'_>,
    staging: &mut [u16],
) -> Result<(u16, usize), StepError> {
    let o = Off::at(G::SLOTS);
    let frame = Frame::new(frames, f)?;
    let k = usize::from(frame.u16_at(o.count())?);
    let cursor = usize::from(frame.u16_at(o.cursor())?);
    let batch = frame.u16_at(o.batch())?;
    load_rows(&frame, &o, k, rows)?;
    let row = asked_row(f, rows, cursor)?;
    let applied = frame.set(o.applied(), o.sets)?;
    set_asked(f, rows, row, applied)?;
    load_runs(&frame, &o, slots, rows, row, staging)?;
    rows.result = frame.u8_at(o.result())?;
    Ok((batch, cursor))
}

/// The frame's rows and state, read back into a staged batch: every row,
/// the cursor row's applied set and the runs after it (CR 614.5, 616.1f).
pub fn load<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<(u16, usize), StepError> {
    let r = cx.g.regions();
    let at = decode_into::<G>(r.frames, r.slots, f, rows, cx.env.staging)?;
    rows.read_effects(cx.env.derive.prog, cx.env.staging);
    Ok(at)
}

/// The cursor row of the suspended `Replace` frame `f`: the event whose
/// replacements its open CR 616.1 choice orders, read without a context so a
/// client can name the event's affected player or object (12 X12). `None`
/// when `f` is not a well-formed frame.
pub fn cursor_event<G: EmitStore + ?Sized>(g: &mut G, f: FrameRef) -> Option<Event> {
    let r = g.regions();
    let o = Off::at(G::SLOTS);
    let frame = Frame::new(r.frames, f).ok()?;
    let k = usize::from(frame.u16_at(o.count()).ok()?);
    let cursor = usize::from(frame.u16_at(o.cursor()).ok()?);
    if frame.packed() {
        return (cursor < k).then(|| packed::row(g, f, &o, cursor));
    }
    frame
        .rows(o.rows(), k)
        .ok()?
        .get(cursor)
        .map(Event::from_bytes)
}

/// Whether protection prevents the damage at the cursor of the suspended
/// `Replace` frame `f`: declining a candidate is then protection first (CR
/// 616.1, 702.16e), which a client names as an effect of its own.
pub fn protection_ordered<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    f: FrameRef,
) -> bool {
    cursor_event(g, f).is_some_and(|ev| crate::replace::protection::contests(g, prog, ch, &[ev], 0))
}

/// Every staged row of the suspended `Replace` frame `f`, copied into `out`,
/// and the cursor row's place: the whole batch a CR 615.7 shield split is
/// about, read without a context as [`cursor_event`] is. `None` when `f` is
/// not a well-formed frame or `out` cannot hold its rows.
pub fn batch_rows<G: EmitStore + ?Sized>(
    g: &mut G,
    f: FrameRef,
    out: &mut [Event],
) -> Option<(usize, usize)> {
    let r = g.regions();
    let o = Off::at(G::SLOTS);
    let frame = Frame::new(r.frames, f).ok()?;
    let k = usize::from(frame.u16_at(o.count()).ok()?);
    let cursor = usize::from(frame.u16_at(o.cursor()).ok()?);
    if frame.packed() {
        let out = out.get_mut(..k)?;
        packed::each_row(&frame, &o, |i, ev| {
            out.get_mut(i).map(|slot| *slot = ev).is_some()
        })
        .ok()?;
        return (cursor < k).then_some((cursor, k));
    }
    let rows = frame.rows(o.rows(), k).ok()?;
    for (slot, b) in out.get_mut(..k)?.iter_mut().zip(rows) {
        *slot = Event::from_bytes(b);
    }
    (cursor < k).then_some((cursor, k))
}

/// The applied set of the cursor row of the `Replace` frame `f` and the union of those of all its rows (CR
/// 614.5), read without a context as [`cursor_event`] is.
pub(super) fn applied_sets<G: EmitStore + ?Sized>(g: &mut G, f: FrameRef) -> Option<(Bits, Bits)> {
    let r = g.regions();
    let o = Off::at(G::SLOTS);
    let frame = Frame::new(r.frames, f).ok()?;
    let k = usize::from(frame.u16_at(o.count()).ok()?);
    let own = frame.set(o.applied(), o.sets).ok()?;
    let (runs, m, _) = tail(&frame, &o, k).ok()?;
    let mut all = own;
    for j in 0..m {
        let set = frame
            .run_set(runs + j * replace_run(o.s) + RUN_SET, o.sets)
            .ok()?;
        for (u, w) in all.iter_mut().zip(set) {
            *u |= w;
        }
    }
    Some((own, all))
}
