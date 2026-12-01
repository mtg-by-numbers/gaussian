//! `gx-core::control::replace`: Replace: CR 616.1 order and choices.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md) ("Data",
//! "Replace frame step"), [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (frame table); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Replace` frame holds a staged event batch while a CR 616.1 choice is
//! open (D2, D7): the cursor row's applied set and candidates, the decider,
//! the batch id, the result bits, the rows inline, 16 bytes each, and the
//! applied sets of the rows after the cursor as runs of equal sets (CR
//! 614.5, 616.1f; a row in no run holds the empty set). Field offsets come
//! from the generated `ReplaceFrame` (07-replace-frame.toml), drawn at four
//! seats: its E-bit sets scale with S, the rest follows them. The frame poses
//! its choice itself (see the handoff's doc conflicts: 04 has it push a
//! `Choose` frame); the legal list is one code per candidate entry,
//! ascending, by 07's pinned entry numbering, which the answer checks first.
//! The answer is atomic: phase 1 runs on the frame's rows before anything is
//! written, and the pop and phases 2 to 4 (`crate::act`), or the next
//! frame's push, run under one undo mark.

use core::mem::offset_of;

use gx_state::event::{EmitError, EmitStore, Event, commit_guard, guard, undo_guard};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_state::zone;
use gx_view::derive::Buffer as _;
use gx_view::repl_index::{self, Bits, flags};

use super::{
    Ask, Ctx, Decision, DecisionKind, Env, Flow, FrameKind, FrameRef, GameStore, StepError,
    push_frame, replace_run, replace_size,
};
use crate::act::{self, At};
use crate::legal::{Sink, class, class_of, code};
use crate::replace::{self as repl, DECLINE, MAX_ROWS, Phase1, ReplError, Rows};

mod rebuild;
pub(super) use rebuild::{Keys, rebuilt};

/// The frame's stage: waiting on the decider's choice.
pub const CHOOSE: u16 = 1;

/// What [`suspend`] writes into a new frame besides the rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Open {
    /// The batch id.
    pub batch: u16,
    /// The row being replaced; rows before it are final.
    pub cursor: usize,
    /// Its earliest-class candidates (CR 616.1).
    pub cand: Bits,
    /// The seat that chooses.
    pub decider: u8,
}

/// Byte offsets inside a `Replace` frame at slot count S.
#[derive(Clone, Copy, Debug)]
struct Off {
    s: usize,
    sets: usize,
    tail: usize,
}

const fn rel(field: usize) -> usize {
    field - offset_of!(ReplaceFrame, decider)
}

/// A run's fields after its first row's u16 (07-replace-frame.toml).
const RUN_LEN: usize = offset_of!(ReplaceFrame, run_len) - offset_of!(ReplaceFrame, run_first);
const RUN_SET: usize = offset_of!(ReplaceFrame, run_applied) - offset_of!(ReplaceFrame, run_first);

impl Off {
    const fn at(s: usize) -> Self {
        let sets = s / 4 / 8;
        Self {
            s,
            sets,
            tail: offset_of!(ReplaceFrame, applied) + 2 * sets,
        }
    }
    const fn applied(&self) -> usize {
        offset_of!(ReplaceFrame, applied)
    }
    const fn cand(&self) -> usize {
        self.applied() + self.sets
    }
    const fn decider(&self) -> usize {
        self.tail
    }
    const fn runs(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, runs))
    }
    const fn step(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, step))
    }
    const fn result(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, result))
    }
    const fn batch(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, batch))
    }
    const fn count(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, count))
    }
    const fn cursor(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, cursor))
    }
    const fn rows(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, rows))
    }
    /// Run `j` of a frame with `k` rows.
    const fn run(&self, k: usize, j: usize) -> usize {
        self.rows() + 16 * k + j * replace_run(self.s)
    }
    const fn pay(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, pay))
    }
}

/// Applied-set runs a frame holds; more is a counted capacity stall.
pub const MAX_RUNS: usize = 32;

/// Payload words a frame holds (two 99-card shuffle orders and more); more
/// is a counted capacity stall.
pub const MAX_PAY: usize = 256;

/// The `c` of a `Shuffle` row whose order was not staged (a `Rng` shuffle
/// folds its own): past any payload, so `emit` finds none.
const NO_ORDER: u32 = 0x00ff_ffff;

/// The largest frame body: eight seats, [`MAX_ROWS`] rows, [`MAX_RUNS`]
/// runs, [`MAX_PAY`] payload words.
const MAX_BODY: usize = replace_size(gx_state::store::n8::S, MAX_ROWS, MAX_RUNS, MAX_PAY);

/// The small tier of [`suspend`]'s staging buffers, in bytes.
const SMALL_BODY: usize = 1024;

fn put(body: &mut [u8], at: usize, bytes: &[u8]) {
    if let Some(x) = body.get_mut(at..at + bytes.len()) {
        x.copy_from_slice(bytes);
    }
}

fn stall(need: usize, free: usize) -> StepError {
    StepError::Stall(CapacityExceeded {
        what: Capacity::Frames,
        need: need as u32,
        free: free as u32,
    })
}

/// The applied-set runs of the rows after `cursor`, as (first row, rows):
/// each maximal stretch of rows holding one non-empty set (CR 614.5). A row
/// in no run holds the empty set. Returns the run count.
fn runs_of(
    rows: &Rows,
    cursor: usize,
    out: &mut [(u16, u16); MAX_RUNS],
) -> Result<usize, StepError> {
    let mut m: usize = 0;
    for i in cursor + 1..rows.n {
        let a = rows.applied_of(i);
        if repl_index::is_empty(&a) {
            continue;
        }
        if let Some(r) = m.checked_sub(1).and_then(|j| out.get_mut(j))
            && usize::from(r.0) + usize::from(r.1) == i
            && rows.applied_of(usize::from(r.0)) == a
        {
            r.1 += 1;
            continue;
        }
        *out.get_mut(m).ok_or_else(|| stall(m + 1, MAX_RUNS))? = (i as u16, 1);
        m += 1;
    }
    Ok(m)
}

/// Writes the runs `runs` of `rows` into `body` (offsets less the header).
fn put_runs(body: &mut [u8], o: &Off, rows: &Rows, runs: &[(u16, u16)]) {
    let mut set = [0u8; repl_index::SET_BYTES];
    for (j, &(first, len)) in runs.iter().enumerate() {
        let at = o.run(rows.n, j) - 8;
        put(body, at, &first.to_le_bytes());
        put(body, at + RUN_LEN, &len.to_le_bytes());
        repl_index::to_bytes(&rows.applied_of(usize::from(first)), &mut set);
        put(body, at + RUN_SET, set.get(..o.sets).unwrap_or(&[]));
    }
}

/// The library size of the seat a `Shuffle` row names: its order's length.
fn library_len<G: EmitStore>(g: &mut G, ev: &Event) -> usize {
    let r = g.regions();
    let seat = ev.seat() as usize;
    if seat >= r.n {
        return 0;
    }
    zone::header_of(r.index, zone::library(seat))
        .and_then(|h| r.zones.get(h))
        .map_or(0, |z| z.len as usize)
}

/// Writes every row into `body` at `rows_at`, each `Shuffle` with its staged
/// order copied from `payload` to `pay_at` and its `c` rebased there (D2:
/// nothing waits in `Scratch`). Returns the payload words written.
fn put_rows<G: EmitStore>(
    g: &mut G,
    body: &mut [u8],
    rows: &Rows,
    payload: &[u16],
    at: (usize, usize),
) -> Result<usize, StepError> {
    let (rows_at, pay_at) = at;
    let mut p = 0;
    for (i, ev) in rows.rows().iter().enumerate() {
        let mut ev = *ev;
        if ev.event_kind() == Some(gx_state::event::EventKind::Shuffle) {
            let len = library_len(g, &ev);
            let c = ev.c() as usize;
            ev = match payload.get(c..c + len) {
                Some(order) if p + len <= MAX_PAY => {
                    for (j, w) in order.iter().enumerate() {
                        put(body, pay_at + 2 * (p + j), &w.to_le_bytes());
                    }
                    let e = ev.with_c(p as u32);
                    p += len;
                    e
                }
                Some(_) => return Err(stall(p + len, MAX_PAY)),
                None => ev.with_c(NO_ORDER),
            };
        }
        put(body, rows_at + 16 * i, &ev.to_bytes());
    }
    Ok(p)
}

/// Moves the staged batch `rows` into a new `Replace` frame at a choice
/// (D2, D7) and returns its offset: every row, the cursor row's applied set,
/// the applied sets of the rows after it (CR 614.5, 616.1f) and the
/// payload its `Shuffle` rows index in `payload`. A full stack, or more than
/// [`MAX_RUNS`] runs or [`MAX_PAY`] payload words, is a counted stall.
pub fn suspend<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows,
    open: &Open,
    payload: &[u16],
) -> Result<u16, StepError> {
    // The staging buffers are zeroed on entry, so a frame that fits the
    // small tier (the frames of every bench and of play at this size) pays
    // for it, not for the widest frame there can be (W6-8).
    let s = g.regions().slots.len();
    let mut runs = [(0u16, 0u16); MAX_RUNS];
    let m = runs_of(rows, open.cursor, &mut runs)?;
    let at = (&runs, m);
    if replace_size(s, rows.n, m, payload.len().min(MAX_PAY)) <= SMALL_BODY {
        suspend_in::<SMALL_BODY, { SMALL_BODY / 2 }, J, L, G>(g, d, log, rows, open, payload, at)
    } else {
        suspend_in::<MAX_BODY, { MAX_BODY.div_ceil(2) }, J, L, G>(
            g, d, log, rows, open, payload, at,
        )
    }
}

/// [`suspend`] with a body of at most `B` bytes and `W` staging words.
fn suspend_in<const B: usize, const W: usize, J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows,
    open: &Open,
    payload: &[u16],
    (runs, m): (&[(u16, u16); MAX_RUNS], usize),
) -> Result<u16, StepError> {
    let s = g.regions().slots.len();
    let o = Off::at(s);
    let k = rows.n;
    let mut body = [0u8; B];
    let p = put_rows(g, &mut body, rows, payload, (o.rows() - 8, o.run(k, m) - 8))?;
    let size = replace_size(s, k, m, p);
    let mut set = [0u8; repl_index::SET_BYTES];
    repl_index::to_bytes(&rows.applied_of(open.cursor), &mut set);
    put(&mut body, o.applied() - 8, set.get(..o.sets).unwrap_or(&[]));
    repl_index::to_bytes(&open.cand, &mut set);
    put(&mut body, o.cand() - 8, set.get(..o.sets).unwrap_or(&[]));
    put(&mut body, o.decider() - 8, &[open.decider]);
    put(&mut body, o.step() - 8, &[CHOOSE as u8]);
    put(&mut body, o.runs() - 8, &[m as u8]);
    put(&mut body, o.result() - 8, &[rows.result]);
    put(&mut body, o.batch() - 8, &open.batch.to_le_bytes());
    put(&mut body, o.count() - 8, &(k as u16).to_le_bytes());
    put(
        &mut body,
        o.cursor() - 8,
        &(open.cursor as u16).to_le_bytes(),
    );
    put(&mut body, o.pay() - 8, &(p as u16).to_le_bytes());
    put_runs(&mut body, &o, rows, runs.get(..m).unwrap_or(&[]));
    let Some(b) = body.get(..size - 8) else {
        return Err(stall(size, B));
    };
    let mut words = [0u16; W];
    let p = super::Push {
        kind: FrameKind::Replace,
        size,
        pc: CHOOSE,
        flags: 0,
    };
    push_frame::<J, L, G>(g, d, log, &mut words, p, b)
}

/// The `Replace` frame's handler: it poses the decider's choice.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let o = Off::at(cx.g.regions().slots.len());
    let seat = cx.read(f.at as usize + o.decider(), 1) as u8;
    // CR 800.4h: a decider who left the game: the next live seat in turn
    // order chooses (13 "Leave"); one mask test. After a departure the
    // rebuild ([`rebuild::rebuilt`]) drops every row of a left seat but its turn and
    // step rows (800.4j), so only such a row reaches this.
    let live = cx.live_mask();
    let answerer = if live & (1 << (seat & 7)) != 0 {
        seat
    } else {
        super::priority::next_live(seat, live, cx.seats())
    };
    Ok(Flow::Decide(Ask {
        seat,
        answerer,
        kind: DecisionKind::Choose,
    }))
}

fn cand_of<G: EmitStore>(g: &mut G, f: FrameRef) -> Bits {
    let r = g.regions();
    let o = Off::at(r.slots.len());
    let at = f.at as usize + o.cand();
    r.frames
        .get(at..at + o.sets)
        .map_or(repl_index::EMPTY, repl_index::from_bytes)
}

/// The legal list: one `CHOOSE` code per candidate entry, ascending, then
/// one `CHOOSE | (DECLINE | i)` per optional candidate `i` (CR 614.1 "you
/// may ... instead"; 07 "Replace frame step"). The decline codes have the
/// top operand bit set, so the list stays ascending.
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) {
    let cand = cand_of(cx.g, f);
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if !sink.push(code(class::CHOOSE, i as u32)) {
            return;
        }
    }
    // A view that cannot be pulled offers no declines; `answer` meets the
    // same error, so nothing is lost by leaving them out here.
    if repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .is_err()
    {
        return;
    }
    // Only a shield can be declined without being optional, and only while
    // another source contends for it (CR 615.7): the rows are read for it.
    let shielded = {
        let Ok(idx) = repl_index::read(&*cx.d) else {
            return;
        };
        let mut m = cand;
        let mut any = false;
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            any |= idx.entry(i).shield != repl_index::NIL;
        }
        any
    };
    let mut rows = Rows::EMPTY;
    let at = if shielded {
        load(cx, f, &mut rows).map_or(usize::MAX, |(_, c)| c)
    } else {
        usize::MAX
    };
    let dv: &G::Derived = &*cx.d;
    let Ok(idx) = repl_index::read(dv) else {
        return;
    };
    let ch = dv.view();
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        let decline = e.flags() & flags::OPTIONAL != 0
            || (e.shield != repl_index::NIL
                && repl::shield_contested(&mut *cx.g, &idx, &ch, &rows, at, i));
        if decline && !sink.push(code(class::CHOOSE, u32::from(DECLINE | i as u16))) {
            return;
        }
    }
}

/// Checks `entry` (an entry, or [`DECLINE`] with one) against the frame's
/// candidates before anything is written: the entry must be a candidate, and
/// only an optional one can be declined (07 "Replace frame step").
fn check_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    entry: u16,
) -> Result<(), act::ActError> {
    let i = usize::from(entry & !DECLINE);
    if !repl_index::has(&cand_of(cx.g, f), i) {
        return Err(act::ActError::Frame(StepError::OutOfRange));
    }
    if entry & DECLINE == 0 {
        return Ok(());
    }
    let idx = repl_index::pull(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(|e| act::ActError::Replace(ReplError::Derive(e)))?;
    // A shield contested by another source can be declined too (CR 615.7);
    // phase 1 checks the contest against the rows.
    let e = idx.entry(i);
    if e.flags() & flags::OPTIONAL == 0 && e.shield == repl_index::NIL {
        return Err(act::ActError::Replace(ReplError::NotCandidate(entry)));
    }
    Ok(())
}

/// The E-bit set at byte `at` of the stack.
fn set_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    sets: usize,
) -> repl_index::Bits {
    let mut set = [0u8; repl_index::SET_BYTES];
    for (j, x) in set.iter_mut().enumerate().take(sets) {
        *x = cx.read(at + j, 1) as u8;
    }
    repl_index::from_bytes(&set)
}

/// Reads the frame's runs back into `rows`: each must lie after the cursor,
/// inside the rows, ascending and disjoint, or the frame is bad.
fn load_runs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows,
    cursor: usize,
) -> Result<(), StepError> {
    let o = Off::at(cx.g.regions().slots.len());
    let base = f.at as usize;
    let m = cx.read(base + o.runs(), 1) as usize;
    let p = cx.read(base + o.pay(), 2) as usize;
    let k = rows.n;
    if f.size as usize != replace_size(o.s, k, m, p) || m > MAX_RUNS || p > MAX_PAY {
        return Err(StepError::BadFrame(f.at));
    }
    load_payload(cx, base + o.run(k, m), p)?;
    let mut next = cursor + 1;
    for j in 0..m {
        let at = base + o.run(k, j);
        let first = cx.read(at, 2) as usize;
        let len = cx.read(at + RUN_LEN, 2) as usize;
        if first < next || len == 0 || first + len > k {
            return Err(StepError::BadFrame(f.at));
        }
        let set = set_at(cx, at + RUN_SET, o.sets);
        for i in first..first + len {
            rows.set_applied(i, set)
                .map_err(|_| StepError::BadFrame(f.at))?;
        }
        next = first + len;
    }
    Ok(())
}

/// Copies the frame's `p` payload words at `at` to the front of `Scratch`'s
/// payload staging, where its `Shuffle` rows' rebased `c` find them.
fn load_payload<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    p: usize,
) -> Result<(), StepError> {
    if cx.env.staging.len() < p {
        return Err(stall(p, cx.env.staging.len()));
    }
    for j in 0..p {
        let w = cx.read(at + 2 * j, 2) as u16;
        if let Some(x) = cx.env.staging.get_mut(j) {
            *x = w;
        }
    }
    Ok(())
}

/// The frame's rows and state, read back into a staged batch: every row,
/// the cursor row's applied set and the runs after it (CR 614.5, 616.1f).
fn load<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows,
) -> Result<(u16, usize), StepError> {
    let o = Off::at(cx.g.regions().slots.len());
    let base = f.at as usize;
    let k = cx.read(base + o.count(), 2) as usize;
    let cursor = cx.read(base + o.cursor(), 2) as usize;
    let batch = cx.read(base + o.batch(), 2) as u16;
    if cursor >= k {
        return Err(StepError::BadFrame(f.at));
    }
    for i in 0..k {
        let at = base + o.rows() + 16 * i;
        let (lo, hi) = (cx.read(at, 8) as u128, cx.read(at + 8, 8) as u128);
        rows.push(Event::from_bytes(&(hi << 64 | lo).to_le_bytes()))
            .map_err(|_| StepError::BadFrame(f.at))?;
    }
    let applied = set_at(cx, base + o.applied(), o.sets);
    rows.set_applied(cursor, applied)
        .map_err(|_| StepError::BadFrame(f.at))?;
    load_runs(cx, f, rows, cursor)?;
    rows.result = cx.read(base + o.result(), 1) as u8;
    Ok((batch, cursor))
}

/// The candidates the open frame `f` offers (the entries of its legal list,
/// ascending; optional ones can also be declined, see [`enumerate`]).
pub fn choices<G: EmitStore>(g: &mut G, f: FrameRef) -> Bits {
    cand_of(g, f)
}

/// Answers the choice with entry `action`'s operand: the `control::resume`
/// hook (`apply` has emitted `ChoiceMade`). An action that is not a
/// `CHOOSE` code of a candidate is refused before anything is written
/// (REVIEW-229 F4, F13). ReplError maps to `BadFrame` (staging to a stall)
/// until `StepError` carries it.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    // REVIEW-main-c078104 F27 (d): the whole argument is the entry; one
    // past `u16` is no candidate, never its low 16 bits.
    let entry = u16::try_from(crate::legal::arg_of(action)).map_err(|_| StepError::OutOfRange)?;
    match answer_frame(cx, f, entry) {
        Ok(acted) => super::sba::resumed(cx, acted),
        Err(e) => Err(step_error(e, f)),
    }
}

pub(super) fn step_error(e: act::ActError, f: FrameRef) -> StepError {
    super::act_error(e, StepError::BadFrame(f.at))
}

/// Answers the `Replace` frame on top with entry `entry` without `step` and
/// `apply` (a caller that drives `act` itself). The pending decision, if
/// any, is answered with `ChoiceMade` first. All or nothing: an entry that
/// is not a candidate writes nothing, and a later error rolls `ChoiceMade`,
/// the pop and the batch back to the open frame (W4-11).
pub fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    env: &mut Env<'_, C>,
    entry: u16,
) -> Result<act::Acted, act::ActError> {
    let mut cx = Ctx::<J, L, G, C>::new(g, d, log, env);
    let f = cx.top().ok_or(act::ActError::Frame(StepError::NoGame))?;
    if f.kind != FrameKind::Replace {
        return Err(act::ActError::Frame(StepError::BadFrame(f.at)));
    }
    check_entry(&mut cx, f, entry)?;
    under_mark(&mut cx, |cx| {
        if cx.decision().map_err(act::ActError::Frame)?.is_some() {
            cx.answer(f.at, code(class::CHOOSE, entry as u32))
                .map_err(act::ActError::Frame)?;
        }
        let acted = answer_frame(cx, f, entry)?;
        super::sba::resumed(cx, acted).map_err(act::ActError::Frame)?;
        Ok(acted)
    })
}

/// Runs `body` under one guard (03 "Undo marks"): a savepoint under the
/// newest open mark, or a mark when none is open, so nested uses (the
/// answer around [`answer_frame`]) take one mark level at most, never one
/// each (REVIEW-main-c078104 F27 (d)). Committed when `body` succeeds,
/// undone when it fails, so the store is as it was.
fn under_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, T>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<T, act::ActError>,
) -> Result<T, act::ActError> {
    let m = guard::<J, L, G>(cx.g, &*cx.log).map_err(|e| act::ActError::Batch(e.into()))?;
    match body(cx) {
        Ok(t) => {
            commit_guard(cx.g, m).map_err(|e| act::ActError::Batch(EmitError::Mark(e)))?;
            Ok(t)
        }
        Err(e) => {
            undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m).map_err(act::ActError::Batch)?;
            Err(e)
        }
    }
}

/// Validates `entry`, replaces the rest of the batch from the frame's rows
/// (phase 1, which writes nothing), then pops the frame and finishes the
/// batch or pushes the next choice's frame under one undo mark (07 "Flow").
/// Nothing is written when `entry` is not a candidate, when the index pull
/// fails (it is what makes 07's entry numbering hold; it does not check it,
/// see [`check_numbering`]), or when phase 1 fails; a refused phase 3 rolls
/// the pop back (W4-11).
fn answer_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    entry: u16,
) -> Result<act::Acted, act::ActError> {
    check_entry(cx, f, entry)?;
    check_numbering(cx)?;
    let mut rows = Rows::EMPTY;
    let (batch, cursor) = load(cx, f, &mut rows).map_err(act::ActError::Frame)?;
    let next = repl::phase1(
        &mut *cx.g,
        &mut *cx.d,
        &mut cx.env.derive,
        &mut rows,
        cursor,
        Some(entry),
    )?;
    carry_on(cx, &mut rows, batch, next)
}

/// Pops the open frame, then finishes the batch or pushes the next choice's
/// frame under one undo mark (phase 3 of [`answer_frame`]).
fn carry_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut Rows,
    batch: u16,
    next: Phase1,
) -> Result<act::Acted, act::ActError> {
    under_mark(cx, |cx| {
        cx.pop().map_err(act::ActError::Frame)?;
        match next {
            Phase1::Choose {
                cursor,
                cand,
                decider,
            } => {
                let open = Open {
                    batch,
                    cursor,
                    cand,
                    decider,
                };
                let frame = suspend::<J, L, G>(cx.g, cx.d, cx.log, rows, &open, cx.env.staging)
                    .map_err(act::ActError::Frame)?;
                Ok(act::Acted::Suspended { frame, batch })
            }
            Phase1::Done => {
                let at = At {
                    batch,
                    cursor: rows.n,
                    chosen: None,
                };
                let env = &mut *cx.env;
                act::finish::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, at, env.staging)
            }
        }
    })
}

/// The frame's sets and its legal list's codes are entry numbers: 07's
/// pinned numbering must hold before any is read back (D17, W4-14). The
/// pull is what makes it hold: every refresh form writes the slot entries
/// in slot order, then the shield rows in row order (gx-view
/// `repl_index::build`; byte-equal to a rebuild from zero, tests
/// `w9_repl_build`, `incremental_oracle`), so no rescan follows it in
/// release (#379); debug builds guard it with [`repl::numbering_ok`].
fn check_numbering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), act::ActError> {
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(|e| act::ActError::Replace(ReplError::Derive(e)))?;
    debug_assert!(
        repl::numbering_ok(&*cx.g, &*cx.d),
        "repl_index entry numbering violated (D17)"
    );
    Ok(())
}
