//! `gx-core::control::step`: Step (CR 500 to 514).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [500 to 505](../../../../docs/rules/500-505-turn-beginning-main.md), [512 to 514](../../../../docs/rules/512-514-ending-phase.md).
//!
//! The `Turn` frame pushes one `Step` frame per step it runs (the step id and
//! phase in the payload). The frame's `pc` walks these stages:
//!
//! | pc | stage | does |
//! |---|---|---|
//! | [`pc::BEGIN`] | begin | `act(StepBegin)` (CR 500.1), then the "until <step>" durations end (one `CeEnd` batch) |
//! | [`pc::ACTIONS`] | turn-based actions | untap (502.3), draw (504.1), cleanup discard (514.1, a `Choose` frame) |
//! | [`pc::WEAR`] | cleanup only | damage wears off and "until end of turn" ends, in one batch (514.2) |
//! | [`pc::CHECK`] | cleanup only | the 514.3a check |
//! | [`pc::PRIORITY`] | priority | pushes `Priority` with the active seat as holder (117.3a, 500.2) |
//! | [`pc::END`] | end | mana pools empty (500.4), `StepEnd`; pops, or repeats cleanup (514.3a) |
//!
//! The untap and cleanup steps give no priority (502.4, 514.3); a cleanup
//! in which SBAs or triggers happened gives priority and repeats (514.3a).
//!
//! **One door** (D4; AUDIT-w4 W4-2). `StepBegin` and every turn-based
//! action are proposed through [`crate::act`], so replacements apply to
//! them (a draw replacement on the draw-step draw, CR 614.11; "skip your
//! untap step", 614.10) and observers see them. Each stage writes the next
//! `pc` before it proposes, so a batch that suspends into a `Replace` frame
//! resumes at the next stage when that frame pops, never repeating the
//! action. A `StepBegin` that a replacement drops or replaces skips the
//! step: the frame pops with nothing of the step done (614.10a, 614.10b),
//! and the `Turn` frame's position goes back to the node before it, so
//! nothing queued after the step runs. Whether it happened is read from the
//! turn plan's `step_no`, which every `StepBegin` fold moves, against the
//! value the frame recorded before proposing (REVIEW-main-c078104 F7): an
//! emitted-row count says nothing when an instead routine emits other rows,
//! and the plan's cursor says nothing when the same step id repeats.

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FrameStep};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::{self, Point};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, choose, combat, priority};
use crate::act::{self, ActError, Acted};

/// Step ids (the `StepBegin` and `StepEnd` operand; CR 500.1), in base
/// turn-plan order. The ids follow 16's `STEP` words.
pub mod id {
    /// Untap step (CR 502).
    pub const UNTAP: u8 = 0;
    /// Upkeep step (CR 503).
    pub const UPKEEP: u8 = 1;
    /// Draw step (CR 504).
    pub const DRAW: u8 = 2;
    /// Precombat main phase (CR 505).
    pub const MAIN1: u8 = 3;
    /// Beginning of combat step (CR 507).
    pub const BEGIN_COMBAT: u8 = 4;
    /// Declare attackers step (CR 508).
    pub const ATTACKERS: u8 = 5;
    /// Declare blockers step (CR 509).
    pub const BLOCKERS: u8 = 6;
    /// Combat damage step (CR 510).
    pub const DAMAGE: u8 = 7;
    /// End of combat step (CR 511).
    pub const END_COMBAT: u8 = 8;
    /// Postcombat main phase (CR 505).
    pub const MAIN2: u8 = 9;
    /// End step (CR 513).
    pub const END: u8 = 10;
    /// Cleanup step (CR 514).
    pub const CLEANUP: u8 = 11;
}

/// Phase ids (CR 500.1). An inserted plan entry with [`PHASE`] set names a
/// whole phase (CR 500.8, 500.10).
pub mod phase {
    /// Beginning phase: untap, upkeep, draw (CR 501).
    pub const BEGINNING: u8 = 0;
    /// Precombat main phase (CR 505).
    pub const MAIN1: u8 = 1;
    /// Combat phase (CR 506).
    pub const COMBAT: u8 = 2;
    /// Postcombat main phase (CR 505).
    pub const MAIN2: u8 = 3;
    /// Ending phase: end, cleanup (CR 512).
    pub const ENDING: u8 = 4;
}

/// Plan-entry bit naming a phase rather than a step.
pub const PHASE: u8 = 0x80;

/// The base turn plan: every step of a turn in CR 500.1 order.
pub const BASE: [u8; 12] = [
    id::UNTAP,
    id::UPKEEP,
    id::DRAW,
    id::MAIN1,
    id::BEGIN_COMBAT,
    id::ATTACKERS,
    id::BLOCKERS,
    id::DAMAGE,
    id::END_COMBAT,
    id::MAIN2,
    id::END,
    id::CLEANUP,
];

/// The phase a step belongs to (CR 500.1).
pub const fn phase_of(step: u8) -> u8 {
    match step {
        0..=2 => phase::BEGINNING,
        3 => phase::MAIN1,
        4..=8 => phase::COMBAT,
        9 => phase::MAIN2,
        _ => phase::ENDING,
    }
}

/// The first and last step of a phase (CR 500.1).
pub const fn steps_of(p: u8) -> (u8, u8) {
    match p {
        phase::BEGINNING => (id::UNTAP, id::DRAW),
        phase::MAIN1 => (id::MAIN1, id::MAIN1),
        phase::COMBAT => (id::BEGIN_COMBAT, id::END_COMBAT),
        phase::MAIN2 => (id::MAIN2, id::MAIN2),
        _ => (id::END, id::CLEANUP),
    }
}

/// Whether the step normally gives priority (CR 502.4, 514.3).
pub const fn has_priority(step: u8) -> bool {
    !matches!(step, id::UNTAP | id::CLEANUP)
}

/// Maximum hand size before modifiers (CR 402.2, 514.1).
pub const HAND_SIZE: i32 = 7;

/// The `Step` frame's stages (its header `pc`).
pub mod pc {
    /// `StepBegin`.
    pub const BEGIN: u16 = 0;
    /// Turn-based actions.
    pub const ACTIONS: u16 = 1;
    /// Cleanup: damage wears off, then the 514.3a check.
    pub const WEAR: u16 = 2;
    /// Push `Priority`.
    pub const PRIORITY: u16 = 3;
    /// Empty pools, `StepEnd`, pop or repeat.
    pub const END: u16 = 4;
    /// Cleanup: the 514.3a check, after the wear-off batch.
    pub const CHECK: u16 = 5;
}

/// `Step` frame flag bits (04-frame-step.toml `flags`).
pub mod flag {
    /// This step gives no priority.
    pub const NO_PRIORITY: u8 = 1;
    /// The turn-based actions are done.
    pub const ACTIONS_DONE: u8 = 2;
    /// This cleanup gave priority, so another cleanup follows (CR 514.3a).
    pub const REPEAT: u8 = 4;
    /// The cleanup discard's batch is taken (CR 514.1: one batch however
    /// many `Choose` rounds a very large hand needs).
    pub const DISCARDING: u8 = 8;
    /// `StepBegin` went into a `Replace` frame: the next stage first checks
    /// whether it happened (the plan's cursor) and ends the step's
    /// durations, or skips the step.
    pub const PROPOSED: u8 = 16;
    /// The end of combat's removals were proposed (CR 511.3): the stage
    /// records it before it proposes, so a suspended batch never repeats.
    pub const COMBAT_ENDED: u8 = 32;
    /// Cleanup (CR 514.3a): an `Sba` frame was pushed from [`pc::CHECK`];
    /// the frame's `sba` byte, which the pass sets when it performs an
    /// action ([`sba_performed`]), tells the next entry whether it did.
    pub const SBA_PUSHED: u8 = 64;
    /// Cleanup (CR 514.3a): an SBA was performed or a trigger was put on
    /// the stack during this cleanup: priority, then another cleanup.
    pub const ACTED: u8 = 128;
}

const H: usize = FrameHeader::SIZE;
const STEP: usize = offset_of!(FrameStep, step);
const PHASE_AT: usize = offset_of!(FrameStep, phase);
const REPEAT: usize = offset_of!(FrameStep, repeat);
const FLAGS: usize = offset_of!(FrameStep, flags);
const STEP_NO: usize = offset_of!(FrameStep, step_no);
const PREV: usize = offset_of!(FrameStep, prev);
const SBA: usize = offset_of!(FrameStep, sba);
const ACTIVE: usize = offset_of!(SeatHeader, active);

/// Pushes the `Step` frame for `step` at [`pc::BEGIN`]; `prev` is the
/// `Turn` frame's last completed node before this step, put back if the
/// step is skipped.
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: u8,
    prev: u8,
) -> Result<u16, StepError> {
    let mut body = [0u8; FrameStep::SIZE - H];
    let fl = if has_priority(step) {
        0
    } else {
        flag::NO_PRIORITY
    };
    if let Some(b) = body.get_mut(STEP - H) {
        *b = step;
    }
    if let Some(b) = body.get_mut(PHASE_AT - H) {
        *b = phase_of(step);
    }
    if let Some(b) = body.get_mut(FLAGS - H) {
        *b = fl;
    }
    if let Some(b) = body.get_mut(STEP_NO - H) {
        *b = cx.g.regions().turn_plan.step_no;
    }
    if let Some(b) = body.get_mut(PREV - H) {
        *b = prev;
    }
    cx.push(FrameKind::Step, pc::BEGIN, &body)
}

/// The active seat (the store header's `active`, CR 102.1).
pub fn active<G: EmitStore>(g: &mut G) -> u8 {
    g.regions().seat_fields.get(ACTIVE).copied().unwrap_or(0)
}

/// The `Step` frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let step = cx.read(at + STEP, 1) as u8;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::PROPOSED != 0 {
        cx.set(at + FLAGS, 1, (fl & !flag::PROPOSED) as u64)?;
        return began(cx, f, step);
    }
    match f.pc {
        pc::BEGIN => return begin(cx, f, step),
        pc::ACTIONS => actions(cx, f, step)?,
        pc::WEAR => {
            cx.set_pc(f.at, pc::CHECK)?;
            if wear_off(cx, f.at)? {
                cx.set_pc(f.at, pc::WEAR)?;
            }
        }
        pc::CHECK => cleanup_check(cx, f)?,
        pc::PRIORITY => {
            if cx.read(at + FLAGS, 1) as u8 & flag::NO_PRIORITY != 0 {
                cx.set_pc(f.at, pc::END)?;
            } else {
                give_priority(cx, f)?;
            }
        }
        pc::END => end(cx, f, step)?,
        _ => return Err(StepError::BadFrame(f.at)),
    }
    Ok(Flow::Continue)
}

/// `act(StepBegin)` with the active seat as the affected seat (CR 500.1,
/// 614.10). The stage moves to [`pc::ACTIONS`] first. A `StepBegin` that
/// did not happen skips the step ([`began`]); one that waits in a `Replace`
/// frame sets [`flag::PROPOSED`], checked when the frame is next on top.
fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<Flow, StepError> {
    cx.set_pc(f.at, pc::ACTIONS)?;
    let a = active(cx.g);
    let ev = Event::new(K::StepBegin, 0).with_seat(a).with_c(step as u32);
    match propose_one(cx, f.at, ev)? {
        Proposed::Done(_) => return began(cx, f, step),
        Proposed::Suspended => {
            let at = f.at as usize + FLAGS;
            let fl = cx.read(at, 1) as u8;
            cx.set(at, 1, (fl | flag::PROPOSED) as u64)?;
        }
    }
    Ok(Flow::Continue)
}

/// After the step's `StepBegin` batch finished: when the fold ran (the
/// plan's `step_no` moved since the frame recorded it) the step's "until"
/// durations end; otherwise the step is skipped (CR 614.10a, 614.10b).
fn began<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<Flow, StepError> {
    let was = cx.read(f.at as usize + STEP_NO, 1) as u8;
    if cx.g.regions().turn_plan.step_no == was {
        return skipped(cx, f);
    }
    // F27 (b): the rest end on the next entry, through [`flag::PROPOSED`].
    if end_durations(cx, f.at, Point::StepBegins(step as u32))? {
        let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
        cx.set(f.at as usize + FLAGS, 1, (fl | flag::PROPOSED) as u64)?;
    }
    Ok(Flow::Continue)
}

/// A skipped step (CR 614.10a): the frame pops with no turn-based action,
/// no priority and no `StepEnd`, and the `Turn` frame's position goes back
/// to the node before the step, so nothing queued after it runs (500.11).
fn skipped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let prev = cx.read(f.at as usize + PREV, 1) as u8;
    cx.pop()?;
    super::turn::step_skipped(cx, prev)?;
    Ok(Flow::Continue)
}

/// What a proposed batch did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Proposed {
    /// Every phase ran; this many rows were emitted (0: all dropped).
    Done(u16),
    /// The batch waits in a `Replace` frame (CR 616.1).
    Suspended,
}

/// Proposes `env.staged[..n]` as one event batch through [`act::act`] (D4).
/// `at` is the proposing frame, named in a refused replacement's error.
pub fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: usize,
) -> Result<Proposed, StepError> {
    if n == 0 {
        return Ok(Proposed::Done(0));
    }
    let env = &mut *cx.env;
    let rows = env.staged.get(..n).ok_or_else(|| full(n))?;
    match act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        Ok(Acted::Done { emitted, .. }) => Ok(Proposed::Done(emitted)),
        Ok(Acted::Suspended { .. }) => Ok(Proposed::Suspended),
        Err(e) => Err(act_error(e, at)),
    }
}

/// Proposes one event through [`act::act`].
pub fn propose_one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    ev: Event,
) -> Result<Proposed, StepError> {
    stage(cx, 0, ev)?;
    propose(cx, at, 1)
}

/// Writes row `i` of `env.staged`; past its end is a capacity stall.
pub fn stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
    ev: Event,
) -> Result<(), StepError> {
    let slot = cx.env.staged.get_mut(i).ok_or_else(|| full(i))?;
    *slot = ev;
    Ok(())
}

fn full(n: usize) -> StepError {
    StepError::Stall(gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Record,
        need: n as u32 + 1,
        free: n as u32,
    })
}

fn act_error(e: ActError, at: u16) -> StepError {
    super::act_error(e, StepError::BadFrame(at))
}

/// Rows of `CeEnd` for the records whose duration ends at `at` (06
/// "Durations"; AUDIT-w4 W4-16), from row `from` of `env.staged`; returns
/// the rows staged and whether every ending record fit.
fn stage_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    at: Point,
) -> Result<(usize, bool), StepError> {
    // No live `CeRecord` (every free bit set): nothing can end, so neither
    // `chars` nor the watch runs (REVIEW-main-1b83484 F35).
    if cx.g.regions().ce_free.iter().all(|&w| w == u32::MAX) {
        return Ok((0, true));
    }
    cx.pull(ViewId::Chars)?;
    let mut out = [0u16; ENDS];
    let room = cx.env.staged.len().saturating_sub(from).min(ENDS);
    let w = {
        let v = cx.d.view();
        let buf = out.get_mut(..room).unwrap_or(&mut []);
        ce::watch(&*cx.g, &v, at, buf)
    };
    for (i, &k) in out.iter().take(w.written).enumerate() {
        stage(cx, from + i, Event::new(K::CeEnd, 0).with_c(k as u32))?;
    }
    Ok((w.written, w.total == w.written))
}

/// `CeEnd` rows one [`ce::watch`] call can return.
const ENDS: usize = 32;

/// Ends every duration that ends at `at`, one `CeEnd` batch per watch call,
/// calling again until the watch's `total` equals what it wrote (F11).
/// `true`: a batch waits in a `Replace` frame with records left past it; the
/// caller runs this stage again once it pops (F27 (b); an ended record is
/// not live, so the watch returns only the rest).
pub fn end_durations<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    at: Point,
) -> Result<bool, StepError> {
    end_after(cx, f, 0, at)
}

/// [`end_durations`] with `n` rows staged before the first `CeEnd` (514.2).
fn end_after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    mut n: usize,
    at: Point,
) -> Result<bool, StepError> {
    for _ in 0..MAX_END_ROUNDS {
        let (k, all) = stage_ends(cx, n, at)?;
        let rows = n + k;
        let waits = rows > 0 && propose(cx, f, rows)? == Proposed::Suspended;
        if waits || all || k == 0 {
            return Ok(waits && !all);
        }
        n = 0;
    }
    Ok(false)
}

/// Bound on [`end_after`]'s rounds: every live record, [`ENDS`] at a time.
const MAX_END_ROUNDS: usize = 64;

/// CR 117.3a: the active seat (or, if it has left, the next live seat,
/// 800.4j) receives priority; the step resumes at [`pc::END`] when the
/// `Priority` frame pops (500.2).
fn give_priority<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    cx.set_pc(f.at, pc::END)?;
    let a = active(cx.g);
    let live = cx.live_mask();
    let n = cx.seats();
    let holder = priority::first_live(a, live, n);
    priority::push(cx, holder)?;
    Ok(())
}

/// The step's turn-based actions (CR 117.2c, 502.3, 504.1, 514.1); `true`
/// once they are done. The active seat's actions are skipped once it has
/// left the game: its turn goes on without it (CR 800.4j; REVIEW-224 F7).
/// The cleanup discard returns `false` while its `Choose` is open: the
/// frame stays at [`pc::ACTIONS`] and checks the hand again when the
/// `Choose` pops, so a hand over 255 cards above the maximum discards in
/// further rounds of the same batch, and [`flag::ACTIONS_DONE`] is set only
/// after the discard (REVIEW-224 F9).
fn actions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<(), StepError> {
    let a = active(cx.g);
    let here = super::choose::has(cx.live_mask(), a);
    let a = a as usize;
    if step == id::CLEANUP && here && discard_to_hand_size(cx, f, a)? {
        return Ok(());
    }
    // The stage moves on before the action is proposed (W4-2).
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    cx.set(at + FLAGS, 1, (fl | flag::ACTIONS_DONE) as u64)?;
    let next = if step == id::CLEANUP {
        pc::WEAR
    } else {
        pc::PRIORITY
    };
    cx.set_pc(f.at, next)?;
    match step {
        id::UNTAP => {
            phasing(cx)?;
            if here {
                untap(cx, f.at, a)?;
            }
        }
        id::DRAW if here => draw(cx, f.at, a)?,
        // CR 508.1, 509.1, 510.1: the combat frames (10).
        id::ATTACKERS if here => {
            combat::attack::push(cx, a as u8)?;
        }
        id::BLOCKERS => combat::block::push(cx)?,
        id::DAMAGE => {
            combat::damage::push(cx)?;
        }
        _ => {}
    }
    Ok(())
}

/// Sets the `Step` frame at `at`'s turn-based-actions-done flag (a host
/// entering mid-step, [`super::turn::enter`]).
pub fn mark_actions_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    let a = at as usize + FLAGS;
    let fl = cx.read(a, 1) as u8;
    cx.set(a, 1, (fl | flag::ACTIONS_DONE) as u64)
}

/// CR 502.1 phasing: **not built** (no `PhaseOut` or `PhaseIn` fold yet);
/// nothing phases.
fn phasing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    Ok(())
}

/// Whether any creature attacks this combat (CR 508.8): a live attacker
/// row in the combatant table.
pub fn attackers_declared<G: EmitStore>(g: &mut G) -> bool {
    combat::any_attacker(g)
}

/// CR 514.3a, the cleanup's [`pc::CHECK`]: the 117.5 hooks run as before
/// priority. An SBA check with candidates pushes the `Sba` frame (its pass
/// performed something when it set the frame's `sba` byte, F6); then pending
/// triggers go on the stack through the `TriggerOrder` frame. Each frame
/// returns here, so the check repeats until neither acts. If either acted
/// during this cleanup, the active seat receives priority and another
/// cleanup follows ([`flag::REPEAT`]); otherwise the step ends with no
/// priority (514.3; audit W4B-6, REVIEW-main F22).
fn cleanup_check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let mut fl = cx.read(at + FLAGS, 1) as u8;
    let mut check_sba = true;
    if fl & flag::SBA_PUSHED != 0 {
        let performed = cx.read(at + SBA, 1) != 0;
        if performed {
            cx.set(at + SBA, 1, 0)?;
        }
        fl = (fl & !flag::SBA_PUSHED) | if performed { flag::ACTED } else { 0 };
        cx.set(at + FLAGS, 1, u64::from(fl))?;
        // A pass that performed nothing ends the SBA loop (704.3).
        check_sba = performed;
    }
    if check_sba && super::sba::check(cx)? {
        return cx.set(at + FLAGS, 1, u64::from(fl | flag::SBA_PUSHED));
    }
    if super::trigger::hook(cx)?.is_some() {
        return cx.set(at + FLAGS, 1, u64::from(fl | flag::ACTED));
    }
    if fl & flag::ACTED != 0 {
        cx.set(at + FLAGS, 1, u64::from(fl | flag::REPEAT))?;
        give_priority(cx, f)
    } else {
        cx.set_pc(f.at, pc::END)
    }
}

/// The slot at entry `i` of zone `z` with its status, controller, damage
/// and current ObjRef.
fn entry<G: EmitStore>(g: &mut G, z: u8, i: usize) -> Option<(ObjRef, u16, u8, u16)> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, z).get(i)?;
    let s = r.slots.get(slot as usize)?;
    Some((
        ObjRef {
            slot,
            incarnation: s.incarnation,
        },
        s.status,
        s.controller(),
        s.damage,
    ))
}

/// CR 502.3: the permanents the active seat controls untap, simultaneously
/// (one event batch); control is the layer-2 controller from `chars` (D12,
/// CR 613.1b; REVIEW-main F7). Phased-out permanents are treated as though
/// they do not exist (702.26b). Untap restrictions (chars) are not built.
fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    let bf = zone::battlefield(cx.layout_seats());
    cx.pull(ViewId::Chars)?;
    let mut n = 0;
    let mut i = 0;
    while let Some((o, st, base, _)) = entry(cx.g, bf, i) {
        i += 1;
        if st & status::TAPPED == 0 || st & status::PHASED_OUT != 0 {
            continue;
        }
        let ctl = chars::get(&cx.d.view(), usize::from(o.slot)).map_or(base, |e| e.controller());
        if ctl as usize != a {
            continue;
        }
        stage(cx, n, Event::untap(0, o.to_u32()))?;
        n += 1;
    }
    propose(cx, f, n)?;
    Ok(())
}

/// CR 504.1: the active seat draws a card, through `act` (a draw
/// replacement applies, 614.11; an empty library sets the drew-from-empty
/// flag, 704.5b). `act` names the card (W4-13).
fn draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    propose_one(cx, f, Event::draw(0, a as u8, 0))?;
    Ok(())
}

/// The seat's maximum hand size (CR 402.2): seven plus its hand modifier
/// (902.3). "No maximum hand size" (chars) is not built.
pub fn max_hand<G: EmitStore>(g: &mut G, s: usize) -> u32 {
    let m = g.regions().seats.get(s).map_or(0, |x| x.hand_mod);
    (HAND_SIZE + m as i32).max(0) as u32
}

fn hand_count<G: EmitStore>(g: &mut G, s: usize) -> u32 {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::hand(s)).len() as u32
}

/// CR 514.1: with more cards than the maximum hand size, the active seat
/// chooses that many to discard: a `Choose` frame over its hand, whose
/// picks become [`discard_row`]s proposed through `act` as one batch when it
/// pops (514.1: simultaneously). [`flag::DISCARDING`] marks the discard
/// begun. Returns whether a `Choose` was pushed.
fn discard_to_hand_size<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    a: usize,
) -> Result<bool, StepError> {
    let over = hand_count(cx.g, a).saturating_sub(max_hand(cx.g, a));
    if over == 0 {
        return Ok(false);
    }
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::DISCARDING == 0 {
        cx.set(at + FLAGS, 1, (fl | flag::DISCARDING) as u64)?;
    }
    let n = over.min(u8::MAX as u32) as u8;
    choose::push(
        cx,
        &choose::Spec {
            kind: choose::kind::HAND,
            seat: a as u8,
            min: n,
            max: n,
            apnap: false,
            dest: f.at,
            reg: 0,
        },
    )?;
    Ok(true)
}

/// The row for a `Choose` pick delivered to a `Step` frame: the cleanup
/// discard (CR 514.1, 701.9) moves the card to its owner's graveyard. The
/// `Choose` frame proposes every pick's row as one batch.
pub fn discard_row(seat: u8, pick: ObjRef) -> Event {
    Event::zone_move(
        0,
        pick.to_u32(),
        pack_dest(zone::graveyard(seat as usize), Pos::Top),
        Cause::Discard,
    )
}

/// CR 514.2: simultaneously, all damage marked on permanents (phased-out
/// ones included) is removed and "until end of turn" effects end: one
/// batch of `ClearDamage`, `DelayedEnd` and `CeEnd` rows through `act`.
/// An expired delayed record ends too (08 "Lifetimes", F27 (b)). `true` as
/// [`end_durations`]; the stage then runs again.
fn wear_off<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
) -> Result<bool, StepError> {
    let bf = zone::battlefield(cx.layout_seats());
    let mut n = 0;
    let mut i = 0;
    while let Some((o, st, _, dmg)) = entry(cx.g, bf, i) {
        i += 1;
        if dmg == 0 && st & status::DEATHTOUCHED == 0 {
            continue;
        }
        stage(cx, n, Event::new(K::ClearDamage, 0).with_a(o.to_u32()))?;
        n += 1;
    }
    n = super::trigger::expire_delayed(cx, n)?;
    end_after(cx, f, n, Point::Cleanup)
}

/// CR 511.3: as the combat phase ends, every combatant is removed from
/// combat and "until end of combat" effects end, in one batch through `act`.
fn end_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
) -> Result<bool, StepError> {
    let n = combat::end_rows(cx, 0)?;
    end_after(cx, f, n, Point::EndOfCombat)
}

/// CR 500.4: unspent mana empties from each seat's pool as the step ends;
/// `EmptyPool` is emitted only for a pool that holds something.
fn empty_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
) -> Result<(), StepError> {
    let n = cx.seats();
    for s in 0..n {
        let full =
            cx.g.regions()
                .seats
                .get(s)
                .is_some_and(|x| x.mana_pool.iter().any(|&v| v != 0));
        if full {
            cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(s as u8), &[])?;
        }
    }
    Ok(())
}

/// The end of the step: pools empty, `StepEnd` (CR 500.2, 500.4); then the
/// frame pops, or a cleanup that gave priority begins again (514.3a).
fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if step == id::END_COMBAT && fl & flag::COMBAT_ENDED == 0 {
        cx.set(at + FLAGS, 1, (fl | flag::COMBAT_ENDED) as u64)?;
        if end_combat(cx, f.at)? {
            cx.set(at + FLAGS, 1, fl as u64)?;
        }
        return Ok(());
    }
    let b = cx.batch()?;
    empty_pools(cx, b)?;
    cx.emit_with(&Event::new(K::StepEnd, b).with_c(step as u32), &[])?;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if step == id::CLEANUP && fl & flag::REPEAT != 0 {
        // `repeat`, `flags` and `step_no` in one write: the new cleanup's
        // `StepBegin` is told from this one's by the plan's `step_no`.
        let rep = u64::from((cx.read(at + REPEAT, 1) as u8).saturating_add(1));
        let no = u64::from(cx.g.regions().turn_plan.step_no);
        let prev = cx.read(at + PREV, 1);
        let v = rep | u64::from(fl & flag::NO_PRIORITY) << 8 | no << 16 | prev << 24;
        cx.set(at + REPEAT, 4, v)?;
        cx.set_pc(f.at, pc::BEGIN)?;
        return Ok(());
    }
    cx.pop()
}

/// The `Sba` pass that the cleanup's 514.3a check pushed performed an
/// action (REVIEW-main-c078104 F6): `step` is the `Step` frame now on top.
/// The cleanup reads it instead of the batch counter, which a dropped batch
/// or the commander-return offer moves without any SBA performed (704.3).
pub fn sba_performed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: FrameRef,
) -> Result<(), StepError> {
    let at = step.at as usize;
    if cx.read(at + FLAGS, 1) as u8 & flag::SBA_PUSHED == 0 {
        return Ok(());
    }
    cx.set(at + SBA, 1, 1)
}
