//! `gx-core::control::replace`: Replace: CR 616.1 order and choices.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md) ("Data",
//! "Replace frame step"), [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (frame table); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Replace` frame holds a staged event batch while a CR 616.1 choice is
//! open (D2, D7): the cursor row's applied set and candidates, the decider,
//! the batch id, the result bits and the rows inline, 16 bytes each. Field
//! offsets come from the generated `ReplaceFrame` (07-replace-frame.toml),
//! drawn at four seats: its two E-bit sets scale with S, the rest follows
//! them. The frame poses its choice itself (see the handoff's doc conflicts:
//! 04 has it push a `Choose` frame); the legal list is one code per
//! candidate entry, ascending. On the answer it pops, replaces the rest of
//! the batch from its rows, and runs phases 2 to 4 (`crate::act`), or pushes
//! a fresh frame at the next choice.

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_view::derive::{Buffer, PullCx, Source};
use gx_view::repl_index::{self, Bits};

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, StepError, frame_size};
use crate::act::{self, At};
use crate::legal::{Sink, class, code};
use crate::replace::{MAX_ROWS, Rows};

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
    sets: usize,
    tail: usize,
}

const fn rel(field: usize) -> usize {
    field - offset_of!(ReplaceFrame, decider)
}

impl Off {
    const fn at(s: usize) -> Self {
        let sets = s / 4 / 8;
        Self {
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
    const fn depth(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, depth))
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
}

/// The largest frame body: eight seats and [`MAX_ROWS`] rows.
const MAX_BODY: usize = frame_size(FrameKind::Replace, gx_state::store::n8::S, MAX_ROWS);

fn put(body: &mut [u8], at: usize, bytes: &[u8]) {
    if let Some(x) = body.get_mut(at..at + bytes.len()) {
        x.copy_from_slice(bytes);
    }
}

/// Moves the staged batch `rows` into a new `Replace` frame at a choice
/// (D2, D7) and returns its offset. A full stack is a counted stall.
pub fn suspend<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows,
    open: &Open,
) -> Result<u16, StepError> {
    let s = g.regions().slots.len();
    let o = Off::at(s);
    let k = rows.n;
    let size = frame_size(FrameKind::Replace, s, k);
    let mut body = [0u8; MAX_BODY];
    let mut set = [0u8; repl_index::SET_BYTES];
    repl_index::to_bytes(&rows.applied_of(open.cursor), &mut set);
    put(&mut body, o.applied() - 8, set.get(..o.sets).unwrap_or(&[]));
    repl_index::to_bytes(&open.cand, &mut set);
    put(&mut body, o.cand() - 8, set.get(..o.sets).unwrap_or(&[]));
    put(&mut body, o.decider() - 8, &[open.decider]);
    put(&mut body, o.step() - 8, &[CHOOSE as u8]);
    let depth = rows.depth.get(open.cursor).copied().unwrap_or(0);
    put(&mut body, o.depth() - 8, &[depth]);
    put(&mut body, o.result() - 8, &[rows.result]);
    put(&mut body, o.batch() - 8, &open.batch.to_le_bytes());
    put(&mut body, o.count() - 8, &(k as u16).to_le_bytes());
    put(
        &mut body,
        o.cursor() - 8,
        &(open.cursor as u16).to_le_bytes(),
    );
    for (i, ev) in rows.rows().iter().enumerate() {
        put(&mut body, o.rows() - 8 + 16 * i, &ev.to_bytes());
    }
    let Some(b) = body.get(..size - 8) else {
        return Err(StepError::Stall(CapacityExceeded {
            what: Capacity::Frames,
            need: size as u32,
            free: MAX_BODY as u32,
        }));
    };
    let mut no_payload: [u16; 0] = [];
    let mut cx = Ctx::<J, L, G>::new(g, d, log, &mut no_payload);
    cx.push_sized(FrameKind::Replace, size, CHOOSE, 0, b)
}

/// The `Replace` frame's handler: it poses the decider's choice.
pub fn run<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let o = Off::at(cx.g.regions().slots.len());
    let seat = cx.read(f.at as usize + o.decider(), 1) as u8;
    Ok(Flow::Decide(Ask {
        seat,
        answerer: seat,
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

/// The legal list: one `CHOOSE` code per candidate entry, ascending.
pub fn enumerate<G: EmitStore>(g: &mut G, f: FrameRef, _kind: DecisionKind, sink: &mut Sink) {
    let mut m = cand_of(g, f);
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if !sink.push(code(class::CHOOSE, i as u32)) {
            return;
        }
    }
}

/// The frame's rows and state, read back into a staged batch.
fn load<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    f: FrameRef,
    rows: &mut Rows,
) -> Result<(u16, usize), StepError> {
    let o = Off::at(cx.g.regions().slots.len());
    let base = f.at as usize;
    let k = cx.read(base + o.count(), 2) as usize;
    let cursor = cx.read(base + o.cursor(), 2) as usize;
    let batch = cx.read(base + o.batch(), 2) as u16;
    for i in 0..k {
        let at = base + o.rows() + 16 * i;
        let (lo, hi) = (cx.read(at, 8) as u128, cx.read(at + 8, 8) as u128);
        rows.push(Event::from_bytes(&(hi << 64 | lo).to_le_bytes()))
            .map_err(|_| StepError::BadFrame(f.at))?;
    }
    let mut set = [0u8; repl_index::SET_BYTES];
    for (j, x) in set.iter_mut().enumerate().take(o.sets) {
        *x = cx.read(base + o.applied() + j, 1) as u8;
    }
    if let Some(a) = rows.applied.get_mut(cursor) {
        *a = repl_index::from_bytes(&set);
    }
    if let Some(dp) = rows.depth.get_mut(cursor) {
        *dp = cx.read(base + o.depth(), 1) as u8;
    }
    rows.result = cx.read(base + o.result(), 1) as u8;
    Ok((batch, cursor))
}

/// The candidates the open frame `f` offers (its legal list, ascending).
pub fn choices<G: EmitStore>(g: &mut G, f: FrameRef) -> Bits {
    cand_of(g, f)
}

/// Answers the choice with entry `action`'s operand: the `control::resume`
/// hook. ReplError maps to `BadFrame` (staging to a stall) until `StepError`
/// carries it (the follow-up that wires this frame into `control`).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    cx: &mut Ctx<'_, J, L, G>,
    f: FrameRef,
    _d: Decision,
    action: u32,
    pcx: &mut PullCx<'_>,
) -> Result<(), StepError>
where
    G::Derived: Buffer,
{
    match answer_frame(cx, pcx, f, (action & 0x00ff_ffff) as u16) {
        Ok(_) => Ok(()),
        Err(act::ActError::Frame(e)) => Err(e),
        Err(act::ActError::Replace(crate::replace::ReplError::Staging)) => {
            Err(StepError::Stall(CapacityExceeded {
                what: Capacity::Frames,
                need: MAX_ROWS as u32 + 1,
                free: MAX_ROWS as u32,
            }))
        }
        Err(act::ActError::Replace(_)) => Err(StepError::BadFrame(f.at)),
        Err(act::ActError::Emit { err, .. } | act::ActError::Batch(err)) => Err(err.into()),
    }
}

/// Answers the `Replace` frame on top with entry `entry` without `step` and
/// `apply`: for callers and tests until the frame is wired into
/// `control::dispatch`, `resume` and `legal::enumerate`.
pub fn answer<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    entry: u16,
) -> Result<act::Acted, act::ActError>
where
    G::Derived: Buffer,
{
    let mut no_payload: [u16; 0] = [];
    let mut cx = Ctx::<J, L, G>::new(g, d, log, &mut no_payload);
    let f = cx.top().ok_or(act::ActError::Frame(StepError::NoGame))?;
    if f.kind != FrameKind::Replace {
        return Err(act::ActError::Frame(StepError::BadFrame(f.at)));
    }
    answer_frame(&mut cx, pcx, f, entry)
}

/// Records the answer (when a decision is pending), pops the frame and
/// finishes the batch from its rows (07 "Flow").
fn answer_frame<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    cx: &mut Ctx<'_, J, L, G>,
    pcx: &mut PullCx<'_>,
    f: FrameRef,
    entry: u16,
) -> Result<act::Acted, act::ActError>
where
    G::Derived: Buffer,
{
    let mut rows = Rows::EMPTY;
    let (batch, cursor) = load(cx, f, &mut rows).map_err(act::ActError::Frame)?;
    if cx.decision().is_some() {
        cx.answer(f.at, f.pc).map_err(act::ActError::Frame)?;
    }
    cx.pop().map_err(act::ActError::Frame)?;
    let at = At {
        batch,
        cursor,
        chosen: Some(entry),
    };
    act::finish::<J, L, G>(cx.g, cx.d, cx.log, pcx, &mut rows, at, cx.payload)
}
