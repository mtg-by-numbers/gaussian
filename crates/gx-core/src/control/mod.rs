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
//! capacity stall: counted in the caller's [`Env`] (`Env::stalls`) and
//! returned, never a panic.
//!
//! Every frame handler takes one [`Ctx`]: the store, its `derived`, the `Full`
//! log and the caller's [`Env`] (the chance source, the program and every
//! `Scratch` region: the legal list, payload staging, exec's staged rows and
//! the derive walk; D2, D5). Views are pulled through `Env::derive`.

pub mod admit;
mod again;
mod answer;
pub(crate) mod cause;
pub mod game;
pub mod leave;
pub mod loops;
pub mod monitor;

pub mod activate;
pub mod cast;
pub mod commander;
pub(crate) mod daynight;
mod pay;
pub(crate) mod phasing;
pub mod priority;
pub mod question;
pub mod rad;
pub mod spend;
pub mod step;
pub mod turn;
pub(crate) mod turn_end;

/// Playing a land, a special action (CR 116.2a, 305).
pub mod land;
pub mod resolve;
pub mod special;

pub mod choose;

pub mod trigger;

pub mod sba;

pub mod ascend;

pub mod follow;
mod last_attacks;
mod links;
mod pairs;

pub mod replace;

pub mod real;

pub mod combat;
pub mod player_rules;
pub mod subgame;

use core::marker::PhantomData;

use gx_state::event::emit::{DECISION_PENDING, frame, frame_set, set_decision};
use gx_state::event::{EmitDerived, EmitError, EmitStore, Event, EventKind as K, emit, facet};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;

use gx_view::derive::{Buffer, Source};

use crate::legal;

/// A store `control` runs: it emits (03) and its views can be pulled (gx-view
/// derive), so handlers, `act` and the Replace frame share one bound.
pub trait GameStore: EmitStore<Derived: Buffer> + Source {}

impl<T: EmitStore<Derived: Buffer> + Source> GameStore for T {}

/// Placeholder so the smoke test has a type to touch.
pub struct Placeholder;

// ---------------------------------------------------------------- frame table

pub mod kind;
pub use kind::{FrameKind, Topic};
pub use pay::every_source;

pub mod size;
pub use size::resolve_size;
pub use size::{
    SBA_OBJECT_CHECKS, SBA_SEAT_MASKS, frame_size, replace_run, replace_set, replace_size,
};

// ---------------------------------------------------------------- stalls

/// A capacity stall as an error; `step` and `apply` count it in
/// `Env::stalls` (04 "Failure modes"; glossary "capacity stall"). No
/// process-wide counter: every game counts its own (W3-9).
fn stall(c: CapacityExceeded) -> StepError {
    StepError::Stall(c)
}

/// Whether `e` is a capacity stall (counted by `step` and `apply`).
pub const fn is_stall(e: &StepError) -> bool {
    matches!(e, StepError::Stall(_) | StepError::NoSlot)
}

/// A derive failure as a step error: a view's capacity stall stays a
/// counted stall (D6, D9), anything else is
/// [`StepError::Derive`].
pub const fn derive_error(e: gx_view::derive::DeriveError) -> StepError {
    match e {
        gx_view::derive::DeriveError::Capacity(v) => StepError::Stall(CapacityExceeded {
            what: Capacity::View,
            need: v as u32,
            free: 0,
        }),
        _ => StepError::Derive,
    }
}

mod cast_asks;
mod errmap;
mod no_answer;
mod resume_frame;
pub use cast_asks::CAST_REPEAT_LIMIT;
pub use errmap::{act_error, exec_error};
pub use resume_frame::Resumed;
use resume_frame::resume;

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
    /// The chance source could not supply a result (tape out, wrong kind).
    Chance(gx_state::rng::ChanceError),
    /// A view pull failed (gx-view derive).
    Derive,
    /// A `Resolve` frame's routine stopped with an exec error at this op
    /// index (05).
    Exec(u16),
    /// The question above the frame at this offset is asked again and again, nobody answers it and
    /// nothing changes: the routine would never end ([`again`]).
    SameQuestion(u16),
    /// The store is a seat's redacted copy taken in the middle of a resolution
    /// (`REDACTED_RESOLVE`): its `Resolve` frame registers were blanked, so the
    /// game cannot play on from it (12 "Redact").
    RedactedResolve,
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
    /// The answering seat (CR 724.5); the seat itself unless another controls it.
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
    /// The answering seat (CR 724.5).
    pub answerer: u8,
    /// Its kind.
    pub kind: DecisionKind,
    /// Which choice a `Choose` decision is (a mana window, a target, ...),
    /// from the posing frame; [`Topic::Plain`] when the kind says it all.
    pub topic: Topic,
    /// Byte offset of the posing frame.
    pub frame: u16,
    /// Number of legal actions; `apply` takes `0..count`. The list itself is
    /// in the caller's `Scratch` while its tag holds ([`legal::posed`]).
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

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let x = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([*x.first()?, *x.get(1)?]))
}

/// Reads the frame at `at` from `frames` (bounds, alignment and kind
/// checked; D7: frames are 8-byte multiples). Never panics (Neon-218 F1).
/// Inlined: `step`'s loop reads the top frame at every dispatch.
#[inline]
pub fn frame_at(frames: &[u8], used: u16, at: u16) -> Option<FrameRef> {
    let a = at as usize;
    let used = used as usize;
    if used > frames.len() || a.checked_add(frame::HEADER)? > used {
        return None;
    }
    let kind = FrameKind::from_u8(*frames.get(a + frame::KIND)?)?;
    let size = u16_at(frames, a + frame::SIZE)?;
    if (size as usize) < frame::HEADER
        || !(size as usize).is_multiple_of(8)
        || a + size as usize > used
    {
        return None;
    }
    Some(FrameRef {
        at,
        kind,
        flags: *frames.get(a + frame::FLAGS)?,
        size,
        pc: u16_at(frames, a + frame::PC)?,
        below: u16_at(frames, a + frame::BELOW)?,
    })
}

/// Header flags a frame may carry: the header packs them in four bits.
pub const MAX_FLAGS: u8 = 0x0f;

pub mod env;
pub use env::{CoreScratch, Env, StoreRng};

/// One transition's working context: the store, its `derived`, the `Full`
/// log and the caller's [`Env`]. Frame handlers take it.
pub struct Ctx<'a, 'e, J, L: ?Sized, G: EmitStore, C> {
    /// The store.
    pub g: &'a mut G,
    /// Its `derived`.
    pub d: &'a mut G::Derived,
    /// The `Full` log (`()` under `NoJournal` and `Undo`).
    pub log: &'a mut L,
    /// The chance source, program and `Scratch` regions.
    pub env: &'a mut Env<'e, C>,
    /// The last cast request and its count in a row (`cast_asks`).
    asks: u64,
    /// The rest of the automatic payment's plan (`cast::autopay::kept`).
    kept: Option<cast::autopay::kept::Kept>,
    /// What each permanent could make (`activate::costs::could`).
    could: Option<activate::could_board::Board>,
    /// What `could::holds` answered this transition.
    asked: Option<activate::could_board::Asked>,
    /// The X a cost leg's filter compares with while a cost stage pays or lists
    /// (CR 107.3a, 601.2b, 602.2b): [`gx_prog::filter::X_UNANNOUNCED`] elsewhere,
    /// where the legs ask only whether some X can pay (`activate::xcost::at_costs`).
    pub(crate) cost_x: i16,
    /// The X supposed for the play whose frame is at an address, while the payment search is asked about
    /// it before its player has said one (CR 107.3a, 601.2b; [`Self::supposing`]); `None` elsewhere.
    supposed: Option<(u16, u16)>,
    /// The object that gave the ability whose cost is asked for, where a part of the cost takes it (CR 113.10,
    /// 201.5a; `activate::costs::grant::with_giver`); 0 elsewhere.
    cost_giver: u32,
    /// The mana value a supposed X adds to the spell whose targets are judged, while the
    /// legal values of X are looked for (CR 202.3e, 601.2b; `cast::candidates::feasible::x`);
    /// 0 elsewhere.
    pub(crate) x_value: u8,
    /// While a listing asks about a cast with a flashback the card was given (`cast::origin::given`): the spell
    /// has it (CR 702.34a).
    pub(crate) given_flashback: bool,
    /// The cast a listing or a test asks about, whose X a "can't cast" rule bounds
    /// (CR 601.3a; `cast::ban`); `None` elsewhere, where a spell on the stack says it.
    ban_for: Option<cast::ban::Asked>,
    j: PhantomData<J>,
}

impl<'a, 'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>
    Ctx<'a, 'e, J, L, G, C>
{
    /// A context over one store.
    pub fn new(
        g: &'a mut G,
        d: &'a mut G::Derived,
        log: &'a mut L,
        env: &'a mut Env<'e, C>,
    ) -> Self {
        Self {
            g,
            d,
            log,
            env,
            asks: 0,
            kept: None,
            could: None,
            asked: None,
            cost_x: gx_prog::filter::X_UNANNOUNCED,
            supposed: None,
            cost_giver: 0,
            x_value: 0,
            given_flashback: false,
            ban_for: None,
            j: PhantomData,
        }
    }

    /// The X of the play in frame `f`: the one announced, 0 before that, or the one supposed for it
    /// (CR 107.3a).
    pub(crate) fn x_of(&mut self, f: FrameRef) -> u16 {
        match self.supposed {
            Some((at, x)) if at == f.at => x,
            _ => self.read(f.at as usize + cast::X_AT, 2) as u16,
        }
    }

    /// `body` with `x` supposed as the X of the play in frame `f`: what its own cost takes is that many.
    pub(crate) fn supposing<R>(
        &mut self,
        f: FrameRef,
        x: u16,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        // Engine point (wrong): the search is asked with nothing of what X takes.
        let x = x * u16::from(!gx_state::mutant::on("supposed-x-of-its-own-cost-unread"));
        let was = self.supposed.replace((f.at, x));
        let out = body(self);
        self.supposed = was;
        out
    }

    /// Emits `ev` with the staged payload.
    pub fn emit(&mut self, ev: &Event) -> Result<ObjRef, StepError> {
        Ok(emit::<J, L, G>(
            self.g,
            self.d,
            self.log,
            ev,
            self.env.staging,
        )?)
    }

    /// Emits `ev` with an explicit payload.
    #[inline(always)]
    pub fn emit_with(&mut self, ev: &Event, payload: &[u16]) -> Result<ObjRef, StepError> {
        // Control kinds take the control-only path (03 "Control-only emit").
        Ok(gx_state::event::emit_control::<J, L, G>(
            self.g, self.d, self.log, ev, payload,
        )?)
    }

    /// A new event-batch id (03 "Event batches").
    pub fn batch(&mut self) -> Result<u16, StepError> {
        Ok(gx_state::event::next_batch(self.g)?)
    }

    /// Seats in this game: the seat header's `n_seats`, clamped to the
    /// layout's N (a two-seat game on the four-seat layout).
    pub fn seats(&mut self) -> usize {
        let r = self.g.regions();
        let n = r.header.seat_fields.first().copied().unwrap_or(0) as usize;
        if (1..=r.n).contains(&n) { n } else { r.n }
    }

    /// The layout's seat count N: what every zone number goes by, never [`Self::seats`], which a game of three
    /// players has fewer of.
    pub fn layout_seats(&mut self) -> usize {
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

    /// Reads `width` (1, 2, 4 or 8) little-endian bytes at frame byte `at`;
    /// zero for any other width or a range past the frames.
    pub fn read(&mut self, at: usize, width: usize) -> u64 {
        let r = self.g.regions();
        let mut b = [0u8; 8];
        if matches!(width, 1 | 2 | 4 | 8)
            && let Some(end) = at.checked_add(width)
            && let Some(src) = r.frames.get(at..end)
            && let Some(dst) = b.get_mut(..width)
        {
            dst.copy_from_slice(src);
        }
        u64::from_le_bytes(b)
    }

    /// Pushes a frame of `kind` and `size` bytes with stage `pc`; `body` is
    /// the payload after the header (shorter is zero-padded, empty is all
    /// zero). The body is packed into `Env::staging` (D2; no stack buffer).
    /// Returns the new frame's offset. A full stack is a counted capacity
    /// stall (04 "Failure modes"); flags above [`MAX_FLAGS`] are refused.
    pub fn push_sized(
        &mut self,
        kind: FrameKind,
        size: usize,
        pc: u16,
        flags: u8,
        body: &[u8],
    ) -> Result<u16, StepError> {
        let p = Push {
            kind,
            size,
            pc,
            flags,
        };
        push_frame::<J, L, G>(self.g, self.d, self.log, self.env.staging, p, body)
    }

    /// Pushes a frame of `kind` at its table size (a `Replace` frame with no
    /// staged rows: use [`push_sized`](Self::push_sized) for those).
    pub fn push(&mut self, kind: FrameKind, pc: u16, body: &[u8]) -> Result<u16, StepError> {
        self.push_sized(kind, frame_size(kind, G::SLOTS, 0), pc, 0, body)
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
    /// `ChoiceMade` whose `a` is the chosen action `code` (W3-12, F8) and
    /// whose `b`/`c` rewrite the posing frame's `pc` and `below` (bytes 4 to
    /// 8 of its header: 03's form for a choice with no register) with the
    /// values they hold. `apply` emits it before the posing frame's `resume`
    /// runs, so the log shows the answer before its effects and a `resume`
    /// may pop its own frame.
    pub fn answer(&mut self, at: u16, code: u32) -> Result<(), StepError> {
        let f = self.frame(at).ok_or(StepError::BadFrame(at))?;
        let ev = Event::new(K::ChoiceMade, 0)
            .with_a(code)
            .with_b(f.pc as u32 | (f.below as u32) << 16)
            .with_c(at as u32 + frame::PC as u32);
        self.emit_with(&ev, &[])?;
        Ok(())
    }

    /// The pending decision, if any. A pending flag over an unknown decision
    /// kind is a bad frame, not "no decision" (Neon-218 F12).
    pub fn decision(&mut self) -> Result<Option<Decision>, StepError> {
        let tag = control_generation(self.d);
        let r = self.g.regions();
        let c = &*r.control;
        if c.flags & DECISION_PENDING == 0 {
            return Ok(None);
        }
        let kind = DecisionKind::from_u8(c.dkind).ok_or(StepError::BadFrame(c.frame))?;
        let (seat, answerer, frame, count) = (c.seat, c.answerer, c.frame, c.count);
        let topic = match self.frame(frame) {
            Some(f) if kind == DecisionKind::Choose => {
                let ckind = if f.kind == FrameKind::Choose {
                    choose::ckind(self, f)
                } else {
                    0
                };
                kind::topic_of(f.kind, f.pc, ckind)
            }
            _ => Topic::Plain,
        };
        Ok(Some(Decision {
            seat,
            answerer,
            kind,
            topic,
            frame,
            count,
            tag,
        }))
    }

    /// Seats in the game: not in the header's left mask.
    pub fn live_mask(&mut self) -> u8 {
        let n = self.seats();
        let r = self.g.regions();
        let all = ((1u16 << n) - 1) as u8;
        all & !r
            .header
            .seat_fields
            .get(core::mem::offset_of!(SeatHeader, left))
            .copied()
            .unwrap_or(0)
    }

    /// Whether the game is over (04 "Algorithms": checked first in `step`'s
    /// loop): the header's `game_over` flag (CR 104.2b, 104.4) or at most one
    /// live seat (CR 104.2a, 104.3a), mulligans included (Neon-218 F4). The
    /// live-seat clause waits while a departure's rest is owed (the tail-owed
    /// bit): the game ends after the departure's last batch (CR 800.4a, #682).
    pub fn game_over(&mut self) -> bool {
        let flags = {
            let r = self.g.regions();
            r.header
                .seat_fields
                .get(core::mem::offset_of!(SeatHeader, flags))
                .copied()
                .unwrap_or(0)
        };
        // At most one live seat: clearing the lowest set bit leaves none
        // (`count_ones() <= 1`, without the bit count at every dispatch).
        let live = self.live_mask();
        flags & GAME_OVER_FLAG != 0
            || (live & live.wrapping_sub(1) == 0 && flags & gx_state::event::verify::TAIL_OWED == 0)
    }

    /// Pulls view `v` through the env's program and walk (gx-view derive).
    #[inline]
    pub fn pull(&mut self, v: gx_view::derive::ViewId) -> Result<gx_view::derive::Pull, StepError> {
        if gx_view::derive::fresh_by_mask(&*self.d, v) {
            return Ok(gx_view::derive::Pull::Fresh);
        }
        self.pull_slow(v)
    }

    #[cold]
    #[inline(never)]
    fn pull_slow(
        &mut self,
        v: gx_view::derive::ViewId,
    ) -> Result<gx_view::derive::Pull, StepError> {
        self.env
            .derive
            .pull(&*self.g, &mut *self.d, v)
            .map_err(derive_error)
    }
}

pub use env::{Push, push_frame};

/// The seat header's `flags` bit set by `GameOver` (13-seat-header.toml).
pub const GAME_OVER_FLAG: u8 = 1 << 1;

/// The `CONTROL` facet's generation in `derived`: every frame and decision
/// event and every rollback bumps it (03, D11).
pub fn control_generation<D: EmitDerived>(d: &mut D) -> u32 {
    d.regions()
        .generation(facet::CONTROL.trailing_zeros() as usize)
}

// ---------------------------------------------------------------- dispatch

fn dispatch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: FrameRef,
) -> Result<Flow, StepError> {
    match top.kind {
        FrameKind::Game => game::run(cx, top),
        FrameKind::Turn => turn::run(cx, top),
        FrameKind::Step => step::run(cx, top),
        FrameKind::Priority => priority::run(cx, top),
        FrameKind::Choose => choose::run(cx, top),
        FrameKind::Replace => replace::run(cx, top),
        FrameKind::Sba => sba::run(cx, top),
        FrameKind::TriggerOrder => trigger::run(cx, top),
        FrameKind::Cast => cast::run(cx, top),
        FrameKind::Activate => activate::run(cx, top),
        FrameKind::Resolve => resolve::run(cx, top),
        FrameKind::DeclareAttackers => combat::attack::run(cx, top),
        FrameKind::DeclareBlockers => combat::block::run(cx, top),
        FrameKind::CombatDamage => combat::damage::run(cx, top),
        other => Ok(Flow::Halt(other)),
    }
}

#[cold]
#[inline(never)]
fn redacted_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Outcome, StepError> {
    if cx.g.regions().control.depth == 0 {
        return Err(StepError::NoGame);
    }
    if let Some(dec) = cx.decision()? {
        return Ok(Outcome::Decision(dec));
    }
    Err(StepError::RedactedResolve)
}

#[cold]
#[inline(never)]
fn redacted_apply() -> Result<Outcome, StepError> {
    Err(StepError::RedactedResolve)
}

/// Runs the top frame until a decision, the game's end, or a frame with no
/// handler (04 "Algorithms"). The game's end is checked first, before a
/// pending decision is returned (Neon-218 F4); with a decision pending it
/// returns that decision and does nothing else. At a new decision it
/// enumerates the legal list once into `env.legal`, emits `SetDecision` and
/// tags the list (04 "Flow"). A capacity stall is counted in `env.stalls`.
pub fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    env: &mut Env<'_, C>,
) -> Result<Outcome, StepError> {
    let approx = env.mana_approx;
    let r = if g.regions().control.flags & gx_state::event::emit::REDACTED_RESOLVE != 0 {
        redacted_step(&mut Ctx::<J, L, G, C>::new(g, d, log, env))
    } else {
        run_step(&mut Ctx::<J, L, G, C>::new(g, d, log, env))
    };
    let r = count(env, r);
    watch(g, d, env, &r, (false, approx));
    r
}

/// The rules monitors' hook (`monitor`): nothing unless the thread is armed,
/// and compiled away without debug assertions.
#[inline(always)]
fn watch<G: GameStore, C>(
    g: &G,
    d: &G::Derived,
    env: &Env<'_, C>,
    r: &Result<Outcome, StepError>,
    was: (bool, u32),
) {
    if monitor::LIVE && gx_state::mutant::monitor::armed() != 0 {
        monitor::after(g, d, env, r, was);
    }
}

fn count<T, C>(env: &mut Env<'_, C>, r: Result<T, StepError>) -> Result<T, StepError> {
    if let Err(e) = &r
        && is_stall(e)
    {
        env.stalls = env.stalls.saturating_add(1);
    }
    r
}

fn run_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Outcome, StepError> {
    let mut again = again::Again::default();
    loop {
        if cx.g.regions().control.depth == 0 {
            return Err(StepError::NoGame);
        }
        // A departure's owed rest (the seat header's tail-owed bit) lands
        // before anything else (a game-ending one as `GameOver` alone,
        // #468), before the game-over check, and no decision is posed while
        // it is owed (13 "Split departure", #584). One header byte while
        // none is owed.
        leave::leave_rest(cx)?;
        if cx.game_over() {
            return Ok(Outcome::Over);
        }
        if let Some(dec) = cx.decision()? {
            return Ok(Outcome::Decision(dec));
        }
        let top = cx
            .top()
            .ok_or_else(|| StepError::BadFrame(cx.g.regions().control.top))?;
        match dispatch(cx, top)? {
            Flow::Continue if top.kind == FrameKind::Choose => again.passed(cx)?,
            Flow::Continue => {}
            Flow::Over => return Ok(Outcome::Over),
            Flow::Halt(k) => return Ok(Outcome::Halt(k)),
            Flow::Decide(ask) => pose(cx, top, ask)?,
        }
    }
}

fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: FrameRef,
    ask: Ask,
) -> Result<(), StepError> {
    // The list is made at the stage `top` was read at, the answer is taken at
    // the stage the frame holds: a handler that moves it has to run again.
    debug_assert!(
        cx.frame(top.at).is_none_or(|f| f.pc == top.pc),
        "a decision posed at a stage its frame has left"
    );
    // CR 401.5: a player learns a new top card at once, so before the next question too.
    if top.kind != FrameKind::Priority {
        cast::origin::top_permit::look_between(cx, top)?;
    }
    // A handler that listed the decision for its own test left the list.
    let n = match legal::take_listed(cx.env.legal_tag) {
        Some(n) => n,
        None => legal::try_fill(cx, top, ask.kind)?,
    };
    // CR 601.2, 603.3d, 734.1: what cannot be finished is ended, not asked.
    if n == 0 && no_answer::end(cx, top)? {
        return Ok(());
    }
    let count = errmap::list_count(n)?;
    let (a, b) = set_decision(ask.seat, ask.answerer, ask.kind as u8, 0, top.at, count);
    cx.emit_with(&Event::new(K::SetDecision, 0).with_a(a).with_b(b), &[])?;
    let generation = control_generation(cx.d);
    let cap = cx.env.legal.len();
    let id = legal::Id {
        addr: legal::store_addr(cx.g),
        generation,
        frame: top.at,
        seat: ask.seat,
        kind: ask.kind as u8,
    };
    legal::set_tag(cx.env.legal_tag, id, count, cap);
    Ok(())
}

/// Answers the current decision with entry `index` of its legal list, then
/// steps (04 "Algorithms"). `tag` must be the decision's tag and `index`
/// below its count, or nothing happens. The list comes from `env.legal` when
/// its tag matches this store and decision, else from [`legal::nth`] (a
/// fork, an import, a rollback or another game on the same `Scratch`).
/// `ChoiceMade` (the action code in `a`) is emitted before the posing
/// frame's `resume`, so its effects follow the answer in the log (F8).
pub fn apply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    env: &mut Env<'_, C>,
    tag: u32,
    index: u16,
) -> Result<Outcome, StepError> {
    let approx = env.mana_approx;
    let r = if g.regions().control.flags & gx_state::event::emit::REDACTED_RESOLVE != 0 {
        redacted_apply()
    } else {
        let mut cx = Ctx::<J, L, G, C>::new(g, d, log, env);
        answer::answer_decision(&mut cx, tag, index).and_then(|()| run_step(&mut cx))
    };
    let r = count(env, r);
    watch(g, d, env, &r, (true, approx));
    r
}
