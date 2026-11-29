//! `gx-core::control`: the frame byte stack, `step()` and `apply()`.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The control stack is store bytes (D7): the control header and decision
//! record, the turn plan, then `6 x S` frame bytes. Every write goes through
//! `gx-state`'s `emit` with the frame and decision kinds (`FramePush`,
//! `FramePop`, `FrameSet`, `SetDecision`, `ChoiceMade`; 03, D4), so undo marks
//! (D6) and the `Full` log (D17) see frames. Control writes never go through
//! `act`: no replacement applies to them (04 "Context").
//!
//! [`step`] runs the top frame until it poses a decision, the game ends, or it
//! reaches a frame with no handler yet ([`Outcome::Halt`]). [`apply`] answers
//! the current decision with an index into the legal list ([`crate::legal`])
//! and steps again. A full stack, a full mark buffer or a full turn plan is a
//! capacity stall: counted ([`stalls`]) and returned, never a panic.

pub mod game;

pub mod turn;

pub mod step;

pub mod priority;

pub mod cast;

pub mod activate;

pub mod resolve;

pub mod choose;

pub mod trigger;

pub mod sba;

pub mod replace;

pub mod combat;

pub mod subgame;

use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering};

use gx_state::event::emit::{
    DECISION_PENDING, NO_BODY, frame, frame_bytes, frame_set, set_decision,
};
use gx_state::event::{EmitDerived, EmitError, EmitStore, Event, EventKind as K, emit, facet};
use gx_state::journal::{CapacityExceeded, FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d03_events_journal::Event as EventRow;
use gx_state::store::d04_control_stack::{
    FrameChoose, FrameGame, FrameHeader, FramePriority, FrameResolve, FrameStep, FrameTurn,
};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::d15_everything_in::FrameSubgame;

use crate::legal::{self, LegalScratch};

/// Placeholder so the smoke test has a type to touch.
pub struct Placeholder;

// ---------------------------------------------------------------- frame table

/// A frame kind: the frame header's `kind` byte, an index into 04's frame
/// table in table order, then 15's reserved kinds appended after the last
/// (15 "Reserved frame kinds", D23).
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameKind {
    /// Start, mulligans, loop ring (CR 103, 104); always the bottom frame.
    Game = 0,
    /// Turn number, active seat (CR 500).
    Turn = 1,
    /// Step, phase, cleanup repeat (CR 500 to 514).
    Step = 2,
    /// Pass counter (CR 117).
    Priority = 3,
    /// Casting a spell (CR 601.2; 05).
    Cast = 4,
    /// Activating an ability (CR 602.2; 05).
    Activate = 5,
    /// Resolving a stack object (CR 608; 05).
    Resolve = 6,
    /// One player choice inside another frame.
    Choose = 7,
    /// Putting pending triggers on the stack (CR 603.3; 08).
    TriggerOrder = 8,
    /// One SBA check (CR 704; 09, D21).
    Sba = 9,
    /// A replacement choice over a staged batch (CR 616.1; 07).
    Replace = 10,
    /// One attacker per action (CR 508; 10, D16).
    DeclareAttackers = 11,
    /// One blocker per action, per defending seat (CR 509; 10).
    DeclareBlockers = 12,
    /// Combat damage assignment (CR 510; 10).
    CombatDamage = 13,
    /// A subgame (CR 729; 15, reserved).
    Subgame = 14,
    /// Grand Melee (CR 807; 15, reserved).
    Melee = 15,
}

impl FrameKind {
    /// Every kind, in table order.
    pub const ALL: [Self; 16] = [
        Self::Game,
        Self::Turn,
        Self::Step,
        Self::Priority,
        Self::Cast,
        Self::Activate,
        Self::Resolve,
        Self::Choose,
        Self::TriggerOrder,
        Self::Sba,
        Self::Replace,
        Self::DeclareAttackers,
        Self::DeclareBlockers,
        Self::CombatDamage,
        Self::Subgame,
        Self::Melee,
    ];

    /// The kind with this header byte.
    pub const fn from_u8(v: u8) -> Option<Self> {
        if (v as usize) < Self::ALL.len() {
            Some(Self::ALL[v as usize])
        } else {
            None
        }
    }

    /// Whether frames of this kind pose decisions themselves (04 frame table).
    pub const fn poses(self) -> bool {
        matches!(
            self,
            Self::Game
                | Self::Priority
                | Self::Choose
                | Self::TriggerOrder
                | Self::DeclareAttackers
                | Self::DeclareBlockers
        )
    }
}

/// Object SBA checks with one slot bitset each in the `Sba` frame
/// (09-sba-frame-map.toml, D21).
pub const SBA_OBJECT_CHECKS: usize = 23;
/// Seat masks after the `Sba` frame's bitsets (09-sba-frame-map.toml).
pub const SBA_SEAT_MASKS: usize = 6;

const fn pad8(n: usize) -> usize {
    n.next_multiple_of(8)
}

/// Bytes of a frame of `kind`, header included, at slot count `s`; `k` is the
/// staged-event count of a `Replace` frame and is ignored for every other
/// kind (04 frame table, D7). Sizes come from the layout records where one
/// exists; see the handoff's doc conflicts for the four that have none.
pub const fn frame_size(kind: FrameKind, s: usize, k: usize) -> usize {
    match kind {
        FrameKind::Game => FrameGame::SIZE,
        FrameKind::Turn => FrameTurn::SIZE,
        FrameKind::Step => FrameStep::SIZE,
        FrameKind::Priority => FramePriority::SIZE,
        FrameKind::Cast | FrameKind::Activate => CastFrame::SIZE,
        FrameKind::Resolve => FrameResolve::SIZE,
        FrameKind::Choose => FrameChoose::SIZE,
        // Seat, count, cursor, then one u16 index per pending row (S/4, 01
        // ledger: 160 at four seats, 320 at eight): 336 at four seats, 656 at
        // eight (04 frame table; no TOML).
        FrameKind::TriggerOrder => FrameHeader::SIZE + 8 + 2 * (s / 4),
        // Head, 23 S-bit sets, 6 seat masks, padded (09-sba-frame-map.toml).
        FrameKind::Sba => pad8(SbaFrame::SIZE + SBA_OBJECT_CHECKS * (s / 8) + SBA_SEAT_MASKS),
        // ReplaceFrame is drawn at four seats with k = 1: its two E-bit sets
        // (E = S/4) scale, the rest does not (07-replace-frame.toml).
        FrameKind::Replace => {
            let fixed = ReplaceFrame::SIZE - FrameHeader::SIZE - 2 * (640 / 4 / 8) - EventRow::SIZE;
            FrameHeader::SIZE + 2 * (s / 4 / 8) + fixed + EventRow::SIZE * k
        }
        // 04 frame table (10 owns the payloads; no TOML yet).
        FrameKind::DeclareAttackers | FrameKind::DeclareBlockers => 32,
        FrameKind::CombatDamage => 24,
        FrameKind::Subgame => FrameSubgame::SIZE,
        // Reserved (15): a header only until its group lands.
        FrameKind::Melee => FrameHeader::SIZE,
    }
}

// ---------------------------------------------------------------- stalls

static STALLS: AtomicU32 = AtomicU32::new(0);

/// Capacity stalls seen by `control` in this process (04 "Failure modes";
/// glossary "capacity stall": counted and visible to the gate).
pub fn stalls() -> u32 {
    STALLS.load(Ordering::Relaxed)
}

fn stall(c: CapacityExceeded) -> StepError {
    STALLS.fetch_add(1, Ordering::Relaxed);
    StepError::Stall(c)
}

// ---------------------------------------------------------------- errors, outcomes

/// Why `step`, `apply` or a frame operation stopped. After an error the
/// transition is abandoned; an `Undo` caller rolls back to its mark.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepError {
    /// A capacity stall (frames, mark buffer, turn plan, slots): counted.
    Stall(CapacityExceeded),
    /// `emit` refused an event (a frame or game bug).
    Emit(EmitError),
    /// No frames: no game was started.
    NoGame,
    /// `game::start` on a store that already has frames.
    Started,
    /// Bytes at this frame offset are not a valid frame.
    BadFrame(u16),
    /// `apply` with no decision pending.
    NoDecision,
    /// `apply` with a tag that is not the current decision's.
    Stale,
    /// `apply` with an index at or past the decision's count.
    OutOfRange,
    /// A frame kind whose resume handler does not exist yet.
    Unbuilt(FrameKind),
    /// Every slot is live (01 "Failure modes"): counted as a stall.
    NoSlot,
    /// A setup that does not fit the store (deck count, empty seat).
    BadSetup,
}

impl From<EmitError> for StepError {
    fn from(e: EmitError) -> Self {
        match e {
            EmitError::Capacity(c) => stall(c),
            other => Self::Emit(other),
        }
    }
}

/// A decision kind: the decision record's `dkind` (04-control.toml).
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecisionKind {
    /// Priority (CR 117).
    Priority = 0,
    /// A `Choose` frame's choice.
    Choose = 1,
    /// Ordering triggers (CR 603.3b).
    TriggerOrder = 2,
    /// Declaring one attacker (CR 508.1).
    DeclareAttackers = 3,
    /// Declaring one blocker (CR 509.1).
    DeclareBlockers = 4,
    /// Keep or mulligan (CR 103.5).
    Mulligan = 5,
}

impl DecisionKind {
    /// The kind with this `dkind` byte.
    pub const fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Priority,
            1 => Self::Choose,
            2 => Self::TriggerOrder,
            3 => Self::DeclareAttackers,
            4 => Self::DeclareBlockers,
            5 => Self::Mulligan,
            _ => return None,
        })
    }
}

/// What a frame asks for when it needs a decision: `step` enumerates the
/// legal list, emits `SetDecision` and returns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ask {
    /// Whose decision it is.
    pub seat: u8,
    /// The answering seat (CR 723.5); the seat itself unless another controls it.
    pub answerer: u8,
    /// Its kind.
    pub kind: DecisionKind,
}

/// A frame handler's result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flow {
    /// The handler emitted events, pushed or popped: dispatch the top again.
    Continue,
    /// The handler needs a decision.
    Decide(Ask),
    /// The game is over.
    Over,
    /// No handler for this kind yet: `step` stops here.
    Halt(FrameKind),
}

/// The current decision as the seat sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Decision {
    /// Whose decision it is.
    pub seat: u8,
    /// The answering seat (CR 723.5).
    pub answerer: u8,
    /// Its kind.
    pub kind: DecisionKind,
    /// Byte offset of the posing frame.
    pub frame: u16,
    /// Number of legal actions; `apply` takes `0..count`.
    pub count: u16,
    /// The decision's tag: the `CONTROL` generation after its `SetDecision`.
    /// `apply` refuses any other value.
    pub tag: u32,
}

/// What `step` stopped at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// A decision is pending.
    Decision(Decision),
    /// The game is over.
    Over,
    /// The top frame has no handler yet.
    Halt(FrameKind),
}

// ---------------------------------------------------------------- frames

/// A frame's header, read from the frame bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FrameRef {
    /// Byte offset of the header in the frame bytes.
    pub at: u16,
    /// Its kind.
    pub kind: FrameKind,
    /// Header flags.
    pub flags: u8,
    /// Bytes, header included.
    pub size: u16,
    /// The frame's position.
    pub pc: u16,
    /// Offset of the frame below, or `frame::NONE_BELOW`.
    pub below: u16,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

/// Reads the frame at `at` from `frames` (bounds and kind checked).
pub fn frame_at(frames: &[u8], used: u16, at: u16) -> Option<FrameRef> {
    let a = at as usize;
    if a + frame::HEADER > used as usize {
        return None;
    }
    let kind = FrameKind::from_u8(frames[a + frame::KIND])?;
    let size = u16_at(frames, a + frame::SIZE);
    if (size as usize) < frame::HEADER || a + size as usize > used as usize {
        return None;
    }
    Some(FrameRef {
        at,
        kind,
        flags: frames[a + frame::FLAGS],
        size,
        pc: u16_at(frames, a + frame::PC),
        below: u16_at(frames, a + frame::BELOW),
    })
}

/// Largest frame body in u16 words: the whole stack at eight seats.
const BODY_WORDS: usize = 6 * gx_state::store::n8::S / 2;

/// One transition's working context: the store, its `derived`, the `Full`
/// log and the payload staging area of `Scratch` (D2). Frame handlers take it.
pub struct Ctx<'a, J, L: ?Sized, G: EmitStore> {
    /// The store.
    pub g: &'a mut G,
    /// Its `derived`.
    pub d: &'a mut G::Derived,
    /// The `Full` log (`()` under `NoJournal` and `Undo`).
    pub log: &'a mut L,
    /// `Scratch` payload staging (shuffle orders, multi-object lists).
    pub payload: &'a mut [u16],
    j: PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog + ?Sized, G: EmitStore> Ctx<'a, J, L, G> {
    /// A context over one store.
    pub fn new(
        g: &'a mut G,
        d: &'a mut G::Derived,
        log: &'a mut L,
        payload: &'a mut [u16],
    ) -> Self {
        Self {
            g,
            d,
            log,
            payload,
            j: PhantomData,
        }
    }

    /// Emits `ev` with the staged payload; a capacity stall is counted.
    pub fn emit(&mut self, ev: &Event) -> Result<ObjRef, StepError> {
        Ok(emit::<J, L, G>(self.g, self.d, self.log, ev, self.payload)?)
    }

    /// Emits `ev` with an explicit payload.
    pub fn emit_with(&mut self, ev: &Event, payload: &[u16]) -> Result<ObjRef, StepError> {
        Ok(emit::<J, L, G>(self.g, self.d, self.log, ev, payload)?)
    }

    /// A new event-batch id (03 "Event batches").
    pub fn batch(&mut self) -> Result<u16, StepError> {
        Ok(gx_state::event::next_batch(self.g)?)
    }

    /// Seat count N.
    pub fn seats(&mut self) -> usize {
        self.g.regions().n
    }

    /// The top frame, if any.
    pub fn top(&mut self) -> Option<FrameRef> {
        let r = self.g.regions();
        if r.control.depth == 0 {
            return None;
        }
        frame_at(r.frames, r.control.used, r.control.top)
    }

    /// The frame at `at`.
    pub fn frame(&mut self, at: u16) -> Option<FrameRef> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, at)
    }

    /// Reads `width` (1, 2, 4 or 8) little-endian bytes at frame byte `at`.
    pub fn read(&mut self, at: usize, width: usize) -> u64 {
        let r = self.g.regions();
        let mut b = [0u8; 8];
        if let Some(src) = r.frames.get(at..at + width) {
            b[..width].copy_from_slice(src);
        }
        u64::from_le_bytes(b)
    }

    /// Pushes a frame of `kind` and `size` bytes with stage `pc`; `body` is
    /// the payload after the header (shorter is zero-padded, empty is all
    /// zero). Returns the new frame's offset. A full stack is a counted
    /// capacity stall (04 "Failure modes").
    pub fn push_sized(
        &mut self,
        kind: FrameKind,
        size: usize,
        pc: u16,
        flags: u8,
        body: &[u8],
    ) -> Result<u16, StepError> {
        let size = pad8(size.max(frame::HEADER));
        let n = size - frame::HEADER;
        if body.len() > n || size / 8 > 0xfff {
            return Err(StepError::BadFrame(self.g.regions().control.used));
        }
        let ev = Event::new(K::FramePush, 0)
            .with_b(pc as u32)
            .with_c(frame_bytes(kind as u8, size, flags));
        if body.is_empty() {
            self.emit_with(&ev.with_a(NO_BODY), &[])?;
        } else {
            let mut w = [0u16; BODY_WORDS];
            let words = n / 2;
            if words > BODY_WORDS {
                return Err(StepError::BadFrame(0));
            }
            for (i, x) in w.iter_mut().enumerate().take(words) {
                let lo = body.get(2 * i).copied().unwrap_or(0);
                let hi = body.get(2 * i + 1).copied().unwrap_or(0);
                *x = u16::from_le_bytes([lo, hi]);
            }
            self.emit_with(&ev.with_a(0), &w[..words])?;
        }
        Ok(self.g.regions().control.top)
    }

    /// Pushes a frame of `kind` at its table size (a `Replace` frame with no
    /// staged rows: use [`push_sized`](Self::push_sized) for those).
    pub fn push(&mut self, kind: FrameKind, pc: u16, body: &[u8]) -> Result<u16, StepError> {
        let s = self.g.regions().slots.len();
        self.push_sized(kind, frame_size(kind, s, 0), pc, 0, body)
    }

    /// Pops the top frame (its bytes are zeroed by the fold).
    pub fn pop(&mut self) -> Result<(), StepError> {
        self.emit_with(&Event::new(K::FramePop, 0), &[])?;
        Ok(())
    }

    /// Writes `width` (1, 2, 4 or 8) bytes of `value` at frame byte `at`.
    pub fn set(&mut self, at: usize, width: usize, value: u64) -> Result<(), StepError> {
        if at > u16::MAX as usize || !matches!(width, 1 | 2 | 4 | 8) {
            return Err(StepError::BadFrame(at as u16));
        }
        let ev = Event::new(K::FrameSet, 0)
            .with_b(value as u32)
            .with_a((value >> 32) as u32)
            .with_c(frame_set(at as u16, width));
        self.emit_with(&ev, &[])?;
        Ok(())
    }

    /// Sets the stage of the frame at `at`.
    pub fn set_pc(&mut self, at: u16, pc: u16) -> Result<(), StepError> {
        self.set(at as usize + frame::PC, 2, pc as u64)
    }

    /// Records the answer to the pending decision and clears its flag: one
    /// `ChoiceMade` over the posing frame's `pc` and `below` (bytes 4 to 8 of
    /// its header), writing `pc` and keeping `below`.
    pub fn answer(&mut self, at: u16, pc: u16) -> Result<(), StepError> {
        let f = self.frame(at).ok_or(StepError::BadFrame(at))?;
        let ev = Event::new(K::ChoiceMade, 0)
            .with_b(pc as u32 | (f.below as u32) << 16)
            .with_c(at as u32 + frame::PC as u32);
        self.emit_with(&ev, &[])?;
        Ok(())
    }

    /// The pending decision, if any.
    pub fn decision(&mut self) -> Option<Decision> {
        let tag = control_generation(self.d);
        let r = self.g.regions();
        let c = &*r.control;
        if c.flags & DECISION_PENDING == 0 {
            return None;
        }
        Some(Decision {
            seat: c.seat,
            answerer: c.answerer,
            kind: DecisionKind::from_u8(c.dkind)?,
            frame: c.frame,
            count: c.count,
            tag,
        })
    }

    /// Seats in the game: not in the header's left mask.
    pub fn live_mask(&mut self) -> u8 {
        let r = self.g.regions();
        let all = ((1u16 << r.n) - 1) as u8;
        all & !r.seat_fields[core::mem::offset_of!(SeatHeader, left)]
    }
}

/// The `CONTROL` facet's generation in `derived`: every frame and decision
/// event and every rollback bumps it (03, D11).
pub fn control_generation<D: EmitDerived>(d: &mut D) -> u32 {
    d.regions()
        .generation(facet::CONTROL.trailing_zeros() as usize)
}

// ---------------------------------------------------------------- dispatch

fn dispatch<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    top: FrameRef,
) -> Result<Flow, StepError> {
    match top.kind {
        FrameKind::Game => game::run(cx, top),
        FrameKind::Turn => turn::run(cx, top),
        FrameKind::Step => step::run(cx, top),
        FrameKind::Priority => priority::run(cx, top),
        FrameKind::Choose => choose::run(cx, top),
        other => Ok(Flow::Halt(other)),
    }
}

fn resume<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    cx: &mut Ctx<'_, J, L, G>,
    posing: FrameRef,
    d: Decision,
    code: u32,
) -> Result<(), StepError> {
    match posing.kind {
        FrameKind::Game => game::resume(cx, posing, d, code),
        FrameKind::Priority => priority::resume(cx, posing, d, code),
        FrameKind::Choose => choose::resume(cx, posing, d, code),
        other => Err(StepError::Unbuilt(other)),
    }
}

/// Runs the top frame until a decision, the game's end, or a frame with no
/// handler (04 "Algorithms"). With a decision already pending it returns that
/// decision and does nothing. At a new decision it enumerates the legal list
/// once into `scratch`, emits `SetDecision` and tags the list (04 "Flow").
pub fn step<J: Journal, L: FullLog + ?Sized, G: EmitStore, X: LegalScratch>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    scratch: &mut X,
) -> Result<Outcome, StepError> {
    let (list, tag, staging) = scratch.parts();
    let mut cx = Ctx::<J, L, G>::new(g, d, log, staging);
    loop {
        if let Some(dec) = cx.decision() {
            return Ok(Outcome::Decision(dec));
        }
        let top = match cx.top() {
            Some(t) => t,
            None if cx.g.regions().control.depth == 0 => return Err(StepError::NoGame),
            None => return Err(StepError::BadFrame(cx.g.regions().control.top)),
        };
        if cx.live_mask().count_ones() <= 1 && game::begun(&mut cx) {
            return Ok(Outcome::Over);
        }
        match dispatch(&mut cx, top)? {
            Flow::Continue => {}
            Flow::Over => return Ok(Outcome::Over),
            Flow::Halt(k) => return Ok(Outcome::Halt(k)),
            Flow::Decide(ask) => {
                let n = legal::fill(cx.g, top, ask.kind, list);
                let count = u16::try_from(n).map_err(|_| {
                    stall(CapacityExceeded {
                        what: gx_state::journal::Capacity::Record,
                        need: n,
                        free: u16::MAX as u32,
                    })
                })?;
                let (a, b) = set_decision(ask.seat, ask.answerer, ask.kind as u8, 0, top.at, count);
                cx.emit_with(&Event::new(K::SetDecision, 0).with_a(a).with_b(b), &[])?;
                let generation = control_generation(cx.d);
                legal::set_tag(tag, legal::store_addr(cx.g), generation, count, list.len());
                // Loop once more: `decision()` now returns it.
            }
        }
    }
}

/// Answers the current decision with entry `index` of its legal list, then
/// steps (04 "Algorithms"). `tag` must be the decision's tag and `index`
/// below its count, or nothing happens. The list comes from `scratch` when
/// its tag matches this store and decision, else from [`legal::nth`] (a
/// fork, an import, a rollback or another game on the same `Scratch`).
pub fn apply<J: Journal, L: FullLog + ?Sized, G: EmitStore, X: LegalScratch>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    scratch: &mut X,
    tag: u32,
    index: u16,
) -> Result<Outcome, StepError> {
    {
        let (list, ltag, staging) = scratch.parts();
        let mut cx = Ctx::<J, L, G>::new(g, d, log, staging);
        let dec = cx.decision().ok_or(StepError::NoDecision)?;
        if dec.tag != tag {
            return Err(StepError::Stale);
        }
        if index >= dec.count {
            return Err(StepError::OutOfRange);
        }
        let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
        let code = if legal::hit(ltag, legal::store_addr(cx.g), tag) {
            list.get(index as usize).copied()
        } else {
            None
        };
        let code = match code {
            Some(c) => c,
            None => {
                legal::nth(cx.g, posing, dec.kind, index as u32).ok_or(StepError::OutOfRange)?
            }
        };
        legal::clear_tag(ltag);
        resume(&mut cx, posing, dec, code)?;
        if cx.decision().is_some() {
            let pc = cx.frame(dec.frame).map_or(posing.pc, |f| f.pc);
            cx.answer(dec.frame, pc)?;
        }
    }
    step::<J, L, G, X>(g, d, log, scratch)
}
