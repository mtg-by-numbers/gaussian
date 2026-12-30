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
//! | [`pc::WEAR_ENDS`] | cleanup only | after a wear-off batch that waited on a choice: only the records left end |
//! | [`pc::CHECK`] | cleanup only | the 514.3a check |
//! | [`pc::PRIORITY`] | priority | pushes `Priority` with the active seat as holder (117.3a, 500.2) |
//! | [`pc::END`] | end | mana pools empty (500.4), `StepEnd`; pops, or repeats cleanup (514.3a) |
//! | [`pc::COMBAT_ENDS`] | end of combat only | as `WEAR_ENDS`, for "until end of combat" (511.3) |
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
//! value the frame recorded before proposing: an
//! emitted-row count says nothing when an instead routine emits other rows,
//! and the plan's cursor says nothing when the same step id repeats.

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FrameStep};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::ce::Point;

use super::cast::origin::{exile_permit, permit};
use super::{
    Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, choose, combat, player_rules, priority,
};
use crate::act::{self, ActError, Acted};

mod attraction;
mod draw;
pub(crate) use attraction::settled as visit_settled;
pub(crate) mod draws;
mod ends;
mod lore;
pub(in crate::control) mod pool;
pub(in crate::control) mod untap;

pub use draw::{discard_row, max_hand};
use draw::{discard_to_hand_size, draw, draw_after_priority};
pub use ends::{
    added_combat, added_extra_turn, ce_can_end, end_durations, end_turn_start, none_used, wake,
};
pub(crate) use ends::{outlasts_phasing, waits_point};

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
    /// Cleanup: the wear-off batch waited in a `Replace` frame with
    /// "until end of turn" records left past it; only those end now
    /// (514.2, 614.5: the damage rows are never proposed again).
    pub const WEAR_ENDS: u16 = 6;
    /// End of combat: as [`WEAR_ENDS`] for "until end of combat" (511.3).
    pub const COMBAT_ENDS: u16 = 7;
    /// Precombat main: the roll to visit Attractions (CR 703.4g), after the lore counters.
    pub const VISIT: u16 = 8;
    /// Precombat main: that roll is made; what it visits (CR 701.52a).
    pub const VISITED: u16 = 9;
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
    /// action ([`sba_performed`]), tells the next entry whether it did, or
    /// that a seat left the game during it ([`departed`]).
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
/// In [`pc::END`], which seat was asked what its unspent mana becomes and what it said (`pool::settle`).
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
    // Engine point (CR 703.2): wrong, the untap step gives priority.
    let untap_priority = gx_state::mutant::on("untap-gives-priority") && step == id::UNTAP;
    let fl = if has_priority(step) || untap_priority {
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
pub fn active<G: EmitStore + ?Sized>(g: &mut G) -> u8 {
    g.regions()
        .header
        .seat_fields
        .get(ACTIVE)
        .copied()
        .unwrap_or(0)
}

/// The combat phase of `seat` that goes on now, by name (`dur::combat_phase`; CR 506.1), else the seat alone.
#[cold]
pub(crate) fn combat_of<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> u32 {
    use gx_state::event::emit::{combat_at, dur};
    let on = active(g) == seat;
    let r = g.regions();
    if !on || !(id::BEGIN_COMBAT..=id::END_COMBAT).contains(&r.turn_plan.cursor) {
        return u32::from(seat);
    }
    let phase = r.combat.get(combat_at::PHASE_IX).copied().unwrap_or(0);
    dur::combat_phase(seat, phase, r.turn_plan.turn_no)
}

/// The combat phase that ends now, as a point where durations end (CR 511.3).
fn combat_ends<G: EmitStore + ?Sized>(g: &mut G) -> Point {
    let seat = active(g);
    Point::EndOfCombat(combat_of(g, seat))
}

/// The `Step` frame's handler. Every step of the turn comes through here. It and its stages have one caller
/// each and are folded into it: left to the compiler, a change beside them moved some out, at a cost of 18
/// to 22 instructions a step.
#[inline(always)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let step = cx.read(at + STEP, 1) as u8;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::PROPOSED != 0 {
        cx.set(at + FLAGS, 1, (fl & !flag::PROPOSED) as u64)?;
        return began(cx, f, (step, false));
    }
    match f.pc {
        pc::BEGIN => return begin(cx, f, step),
        pc::ACTIONS => actions(cx, f, step)?,
        pc::WEAR => {
            cx.set_pc(f.at, pc::CHECK)?;
            pool::wear(cx)?;
            if ends::wear_off(cx, f.at)? {
                cx.set_pc(f.at, pc::WEAR_ENDS)?;
            }
        }
        pc::WEAR_ENDS => {
            let at = ends::cleanup(cx.g);
            ends::rest(cx, f.at, pc::WEAR_ENDS, pc::CHECK, at)?;
        }
        pc::COMBAT_ENDS => {
            let at = combat_ends(cx.g);
            ends::rest(cx, f.at, pc::COMBAT_ENDS, pc::END, at)?;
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
        pc::VISIT => {
            let a = active(cx.g);
            attraction::roll(cx, f.at, a)?;
        }
        pc::VISITED => {
            let a = active(cx.g);
            attraction::visit(cx, f.at, a)?;
        }
        _ => return Err(StepError::BadFrame(f.at)),
    }
    Ok(Flow::Continue)
}

/// `act(StepBegin)` with the active seat as the affected seat (CR 500.1,
/// 614.10). The stage moves to [`pc::ACTIONS`] first. A `StepBegin` that
/// did not happen skips the step ([`began`]); one that waits in a `Replace`
/// frame sets [`flag::PROPOSED`], checked when the frame is next on top.
#[inline(always)]
fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<Flow, StepError> {
    cx.set_pc(f.at, pc::ACTIONS)?;
    if step == id::BEGIN_COMBAT {
        // CR 511.3, 508.7a: the last combat's declared defenders end.
        super::combat::declared::clear(cx, f.at)?;
    }
    let a = active(cx.g);
    let ev = Event::new(K::StepBegin, 0).with_seat(a).with_c(step as u32);
    match propose_one(cx, f.at, ev)? {
        Proposed::Done(n) => return began(cx, f, (step, n > 0)),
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
    (step, emitted): (u8, bool),
) -> Result<Flow, StepError> {
    let was = cx.read(f.at as usize + STEP_NO, 1) as u8;
    // Engine points (CR 614.10, 614.10b): a step whose beginning a skip dropped
    // still runs; the action a skip put in its place begins the step.
    let runs = gx_state::mutant::on("dropped-step-still-runs")
        || (emitted && gx_state::mutant::on("instead-action-begins-skipped-step"));
    if cx.g.regions().turn_plan.step_no == was && !runs {
        return skipped(cx, f);
    }
    if step == id::UPKEEP {
        exile_permit::at(cx, permit::Point::Upkeep)?;
    }
    // F27 (b): the rest end on the next entry, through [`flag::PROPOSED`].
    if end_durations(cx, f.at, Point::StepBegins(step as u32))? {
        let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
        cx.set(f.at as usize + FLAGS, 1, (fl | flag::PROPOSED) as u64)?;
    } else if step == id::MAIN1 || step == id::MAIN2 {
        super::turn::main_began(cx)?;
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
    // CR 302.6: the turn has begun all the same.
    if cx.read(f.at as usize + STEP, 1) as u8 == id::UNTAP {
        let seat = active(cx.g);
        super::follow::while_out::untap_skipped(cx, seat)?;
    }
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
    let via = (rows, &mut *env.chance);
    match act::shuffle::act_via::<J, L, G, C>(cx.g, cx.d, cx.log, &mut env.derive, via) {
        Ok(Acted::Done { emitted, .. }) => Ok(Proposed::Done(emitted)),
        Ok(Acted::Suspended { .. }) => Ok(Proposed::Suspended),
        Err(e) => Err(act_error(e, at)),
    }
}

/// Emits a cost's one event `ev`, and in its batch the act `did` that paying with it is, through `act`, a
/// library-joining replacement's shuffle drawn from the game's chance source (CR 614.6, 701.24a).
pub(in crate::control) fn act_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ev: Event,
    did: Option<Event>,
) -> Result<Acted, act::ActError> {
    let env = &mut *cx.env;
    let (one, both);
    let rows: &[Event] = if let Some(did) = did {
        both = [ev, did];
        &both
    } else {
        one = [ev];
        &one
    };
    // Engine point (CR 701.24a): wrong, a cost's shuffle takes nothing from the game's chance source.
    if gx_state::mutant::on("cost-shuffle-ignores-the-chance-source") {
        let via = (rows, &mut act::shuffle::Unshuffled);
        return act::shuffle::act_via::<J, L, G, _>(cx.g, cx.d, cx.log, &mut env.derive, via);
    }
    let via = (rows, &mut *env.chance);
    act::shuffle::act_via::<J, L, G, C>(cx.g, cx.d, cx.log, &mut env.derive, via)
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
        what: gx_state::journal::Capacity::StagedRows,
        need: n as u32 + 1,
        free: n as u32,
    })
}

fn act_error(e: ActError, at: u16) -> StepError {
    super::act_error(e, StepError::BadFrame(at))
}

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
    let mut holder = priority::first_live(super::combat::priority_from(cx.g, a, n), live, n);
    // Engine point (CR 507.2): the beginning of combat step starts priority
    // with the next seat, not the active one.
    // Engine point (CR 117.3a, 117.3): every step starts priority with the
    // seat after the active one.
    if (gx_state::mutant::on("begin-combat-priority-to-next")
        && cx.g.regions().turn_plan.cursor == id::BEGIN_COMBAT)
        || gx_state::mutant::on("step-passes-priority")
    {
        holder = priority::next_live(holder, live, n);
    }
    priority::push(cx, holder)?;
    Ok(())
}

/// The step's turn-based actions (CR 117.2c, 502.3, 504.1, 514.1); `true`
/// once they are done. The active seat's actions are skipped once it has
/// left the game: its turn goes on without it (CR 800.4j).
/// The cleanup discard returns `false` while its `Choose` is open: the
/// frame stays at [`pc::ACTIONS`] and checks the hand again when the
/// `Choose` pops, so a hand over 255 cards above the maximum discards in
/// further rounds of the same batch, and [`flag::ACTIONS_DONE`] is set only
/// after the discard.
#[inline(always)]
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
    let next = match step {
        id::CLEANUP => pc::WEAR,
        id::MAIN1 => attraction::after_lore(cx, here),
        _ => pc::PRIORITY,
    };
    cx.set_pc(f.at, next)?;
    match step {
        id::UNTAP => untap::step(cx, f.at, a, here)?,
        // Engine point (CR 110.5c): a permanent loses its tapped status at the
        // start of combat, though nothing changed it.
        id::BEGIN_COMBAT if here && gx_state::mutant::on("status-lost-at-step-change") => {
            untap::untap(cx, f.at, a)?;
        }
        id::DRAW if here && !draw_after_priority() => {
            draws::note(cx, at, a)?;
            draw(cx, f.at, a)?;
        }
        // CR 503.1, 702.62a: suspend's upkeep trigger, for each suspended card.
        // CR 702.30a: then the upkeep that has begun ends each echo gain.
        id::UPKEEP if here => {
            super::special::suspend::upkeep(cx, a as u8)?;
            crate::act::echo::upkeep(cx, a as u8)?;
        }
        // CR 122.1i, 505.1a: the rad counters' inherent trigger, at the
        // beginning of the active seat's precombat main phase (the turn's
        // first main phase; an added one runs as a postcombat main).
        id::MAIN1 if here => {
            crate::trigger::inherent::rad_precombat_main::<J, L, G>(cx.g, cx.d, cx.log, a as u8)
                .map_err(crate::trigger::step_error)?;
            // CR 715.3c, 703.4f: the Saga lore counters.
            lore::put(cx, f.at, a)?;
        }
        // Engine point (CR 505.4): the lore counters come at a postcombat main too.
        id::MAIN2 if here && gx_state::mutant::on("lore-step-also-postcombat") => {
            lore::put(cx, f.at, a)?;
        }
        // CR 508.1, 509.1, 510.1: the combat frames (10).
        // Engine points (CR 703.4i, 703.4j): wrong, no declaration is made as
        // the declare attackers or declare blockers step begins.
        id::ATTACKERS if here && !gx_state::mutant::on("attackers-not-declared") => {
            combat::attack::push(cx, a as u8)?;
        }
        id::BLOCKERS if !gx_state::mutant::on("blockers-not-declared") => combat::block::push(cx)?,
        // CR 726.2: the monarch's inherent end-step trigger.
        id::END if here => {
            crate::trigger::inherent::monarch_end_step::<J, L, G>(cx.g, cx.d, cx.log, a as u8)
                .map_err(crate::trigger::step_error)?;
        }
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
/// priority (514.3; audit W4B-6).
#[inline(always)]
fn cleanup_check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let mut fl = cx.read(at + FLAGS, 1) as u8;
    let mut check_sba = true;
    if fl & flag::SBA_PUSHED != 0 {
        // 1: the pass performed an action; 2: a seat left during it
        // ([`departed`]), so the check repeats without that alone giving
        // priority (800.4a, 704.3).
        let v = cx.read(at + SBA, 1);
        let performed = v == 1;
        if v != 0 {
            cx.set(at + SBA, 1, 0)?;
        }
        fl = (fl & !flag::SBA_PUSHED) | if performed { flag::ACTED } else { 0 };
        cx.set(at + FLAGS, 1, u64::from(fl))?;
        // A pass that performed nothing ends the SBA loop (704.3), unless
        // a departure changed the game during it.
        check_sba = v != 0;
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

/// The end of the step: pools empty, `StepEnd` (CR 500.2, 500.4); then the
/// frame pops, or a cleanup that gave priority begins again (514.3a).
#[inline(always)]
fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    step: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if draw_after_priority() && step == id::DRAW && fl & flag::DISCARDING == 0 {
        cx.set(at + FLAGS, 1, (fl | flag::DISCARDING) as u64)?;
        let a = active(cx.g);
        if super::choose::has(cx.live_mask(), a) {
            draw(cx, f.at, a as usize)?;
        }
        return Ok(());
    }
    if super::turn_end::combat_ends(cx, step) && fl & flag::COMBAT_ENDED == 0 {
        cx.set(at + FLAGS, 1, (fl | flag::COMBAT_ENDED) as u64)?;
        exile_permit::at(cx, permit::Point::CombatEnds)?;
        if ends::end_combat(cx, f.at)? {
            cx.set_pc(f.at, pc::COMBAT_ENDS)?;
        }
        return Ok(());
    }
    let b = cx.batch()?;
    if !pool::empty_pools(cx, (f.at, b), step)? {
        return Ok(());
    }
    cx.emit_with(&Event::new(K::StepEnd, b).with_c(step as u32), &[])?;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if super::turn_end::repeat_cleanup(cx, step, fl)? {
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
/// action: `step` is the `Step` frame now on top.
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

/// A seat left the game while the cleanup's 514.3a pass was open (CR
/// 800.4a, 704.3; #503): the `Step` frame below with [`flag::SBA_PUSHED`]
/// set gets `sba` 2 unless its pass already performed an action, so
/// [`cleanup_check`] checks again after the pass pops, even when the
/// rebuilt pass performed nothing (an Aura the departure left on nothing).
/// One walk down the frames, on a departure only.
pub fn departed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let mut at = cx.top();
    for _ in 0..u16::from(u8::MAX) {
        let Some(f) = at else {
            return Ok(());
        };
        if f.kind == FrameKind::Step {
            let a = f.at as usize;
            let pushed = cx.read(a + FLAGS, 1) as u8 & flag::SBA_PUSHED != 0;
            if pushed && cx.read(a + SBA, 1) == 0 {
                cx.set(a + SBA, 1, 2)?;
            }
            return Ok(());
        }
        if f.below == gx_state::event::emit::frame::NONE_BELOW {
            return Ok(());
        }
        at = cx.frame(f.below);
    }
    Ok(())
}
