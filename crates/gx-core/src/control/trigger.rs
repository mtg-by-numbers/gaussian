//! `gx-core::control::trigger`: TriggerOrder: putting triggers on the stack (CR 603.3).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Placement");
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! [`hook`] runs from the `Priority` frame's CR 117.5 loop (the next time a
//! player would receive priority, CR 603.3): it pends the state triggers
//! whose state holds (603.8), then pushes a `TriggerOrder` frame when the
//! pending area holds a row. The frame takes seats in APNAP order from the
//! active seat (603.3b, 101.4): a seat with one pending row puts it; a seat
//! with two or more chooses which goes on the stack next, one
//! `TriggerOrder` decision per row, so it orders its own. Each put is a
//! `TriggerPut` of the row and a `PushAbility` of a new stack object naming
//! the row's source and ability (603.3a: the row's controller). The frame
//! pops when the pending area is empty.
//!
//! A compiled trigger with modes chooses one as it is put (CR 603.3c,
//! 700.2a), and one with targets chooses them (CR 603.3d; [`targets`]): a
//! row that no mode, or a target, has a legal candidate for is dropped, and
//! after the put the frame's pc names the choice being made. A stage that
//! finds the current choice with no candidate (a seat left, CR 800.4a)
//! removes the ability from the stack (603.3d).
//!
//! Before any row is placed, the "until" returns of one event run together
//! in one batch and leave the pending area unplaced (CR 610.3, 610.3d;
//! [`until`]).
//!
//! The order of rows is read from the store's pending area each time (rows
//! in ascending row order), never kept in the frame: the pending area is
//! canonical (D1), so a fork or a rollback at a `TriggerOrder` decision
//! poses the same list.

use gx_state::event::emit::{pflag, trig_put};
use gx_state::event::{EmitError, Event, EventKind as K, commit_guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::act::while_over;
use crate::control::priority::apnap;
use crate::legal::{Sink, class, class_of, code};

pub(in crate::control) mod chooser;
pub(in crate::control) mod count;
mod divide;
mod modes;
mod run;
pub(crate) mod targets;
mod until;

pub(super) use until::{
    exile_spell as myriad_exile_spell, returns as until_returns,
    sacrifice_spell as encore_sac_spell, spell as until_return_spell,
};

/// The used rows of the pending area, ascending: one step per used row,
/// read from the free words (not one test per row).
fn used(free: &[u32], len: usize) -> impl Iterator<Item = usize> + '_ {
    free.iter()
        .enumerate()
        .flat_map(move |(w, &x)| {
            let mut m = !x;
            core::iter::from_fn(move || {
                if m == 0 {
                    return None;
                }
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                Some(32 * w + i)
            })
        })
        .take_while(move |&i| i < len)
}

/// One scan of the pending area (W4B-7 item 5): each seat's row count and
/// lowest row, and the lowest row whose controller left the game (an
/// "until" return, a one-shot effect, is no such row).
struct Census {
    count: [u16; 16],
    first: [u16; 16],
    departed: Option<usize>,
    /// A live row waits for the next round (see [`bound`]).
    held: bool,
    /// Whether an "until" return waits (CR 610.3; [`until::returns`]).
    once: bool,
}

/// The frame byte of the round's bound: the batch of the round's first put,
/// plus [`BOUND_SET`], in the four bytes after the header.
const BOUND_AT: usize = gx_state::event::emit::frame::HEADER;
/// Set in the stored bound when a put has started the round (batch 0 is a
/// batch like any other).
const BOUND_SET: u64 = 1 << 16;
/// Set in the stored bound once a census has found a row that waits: the
/// listing of a decision then filters by the bound, and otherwise (the common
/// round, no trigger set off while the triggers were put) it reads no batch.
///
/// Bits 20 to 27 are [`chooser`]'s, 0 but while another player chooses an
/// ability's targets: the mark of a held row keeps them, and a round's first
/// put and its end write the whole word once they are 0 again.
const BOUND_HELD: u64 = 1 << 17;

/// The batch of this round's first put, if one has been made (CR 603.3b): a
/// row of that batch or a later one triggered while the round's triggers
/// were being put, so it waits for the next round. Kept in the frame, which
/// a fork or a rollback copies with the store (D1).
fn bound_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u64 {
    cx.read(f.at as usize + BOUND_AT, 4)
}

/// The bound in a stored word.
fn bound_of(v: u64) -> Option<u16> {
    (v & BOUND_SET != 0).then_some(v as u16)
}

/// Whether a row of event batch `batch` triggered after the bound (u16
/// batch ids wrap: a later batch is less than half the range ahead).
fn held(bound: Option<u16>, batch: u16) -> bool {
    bound.is_some_and(|b| batch.wrapping_sub(b) < 0x8000)
}

fn census<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bound: Option<u16>,
) -> Census {
    let live = u32::from(cx.live_mask());
    let r = cx.g.regions();
    let mut c = Census {
        count: [0; 16],
        first: [u16::MAX; 16],
        departed: None,
        held: false,
        once: false,
    };
    for i in used(r.pending_free, r.pending.len()) {
        let Some(p) = r.pending.get(i) else { continue };
        let s = usize::from(p.controller & 15);
        c.once |= p.flags & pflag::ONE_SHOT != 0;
        // A departed seat's "until" return still happens (CR 610.3, 800.4a):
        // it is no trigger to drop (CR 800.4d); `until::returns` does it.
        if live & (1 << s) == 0 && p.flags & pflag::ONE_SHOT != 0 {
            continue;
        }
        if live & (1 << s) == 0 {
            c.departed = c.departed.or(Some(i));
            continue;
        }
        if row_held(bound, p.batch) {
            c.held = true;
            continue;
        }
        if let (Some(n), Some(f)) = (c.count.get_mut(s), c.first.get_mut(s)) {
            *n += 1;
            *f = (*f).min(i as u16);
        }
    }
    c
}

/// The used pending rows controlled by `seat`, in ascending row order.
fn rows_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bound: Option<u16>,
    sink: &mut Sink,
) {
    let r = cx.g.regions();
    for i in used(r.pending_free, r.pending.len()) {
        // `nth` stops at its entry (04 "Legal lists"): no scan past it.
        if r.pending
            .get(i)
            .is_some_and(|p| p.controller == seat && !row_held(bound, p.batch))
            && !sink.push(code(class::ORDER, i as u32))
        {
            return;
        }
    }
}

/// [`held`], but a row waits only where the mutant leaves the rule in place.
fn row_held(bound: Option<u16>, batch: u16) -> bool {
    held(bound, batch) && !gx_state::mutant::on("trigger-during-put-joins-order")
}

/// Whether any pending row is used.
fn any_pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let r = cx.g.regions();
    used(r.pending_free, r.pending.len()).next().is_some()
}

/// The seat placing now: the first live seat in APNAP order from the
/// active seat with a pending row (CR 603.3b), with its row count and
/// lowest row.
fn placing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Census,
) -> Option<(u8, u16, usize)> {
    let n = cx.layout_seats();
    let live = cx.live_mask();
    let active =
        cx.g.regions()
            .header
            .seat_fields
            .get(core::mem::offset_of!(SeatHeader, active))
            .copied()
            .unwrap_or(0);
    apnap(active, live, n).find_map(|s| {
        let k = c.count.get(usize::from(s)).copied().unwrap_or(0);
        let first = c.first.get(usize::from(s)).copied().unwrap_or(u16::MAX);
        (k > 0).then_some((s, k, usize::from(first)))
    })
}

/// Drops pending row `row` unplaced: its controller left the game (CR
/// 800.4a; `TriggerPut` with `DROP`).
fn drop_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::TriggerPut, b)
        .with_c(row as u32)
        .with_cause(trig_put::DROP);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Drops every pending row unplaced. Only the wrong branches of
/// `turn_end`'s engine points `end-turn-keeps-cleanup-quiet` and
/// `end-combat-drops-new-triggers` call it (CR 725.1f, 725.2f).
#[cold]
pub(super) fn drop_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let n = cx.g.regions().pending.len();
    for _ in 0..n {
        let next = {
            let r = cx.g.regions();
            used(r.pending_free, r.pending.len()).next()
        };
        let Some(row) = next else {
            break;
        };
        drop_row(cx, row)?;
    }
    Ok(())
}

/// CR 117.5's trigger step (08 "Placement"): pends the state triggers whose
/// state holds, then pushes a `TriggerOrder` frame when a row is pending.
/// `None` when nothing is pending.
pub fn hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    // A program with no state trigger skips the check and its view pull.
    if cx.env.derive.prog.rare() & gx_prog::rare::STATE != 0 {
        crate::trigger::check_state::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive)
            .map_err(crate::trigger::step_error)?;
    }
    if !any_pending(cx) {
        return Ok(None);
    }
    // Engine point (CR 603.3): wrong, a waiting trigger goes on the stack only
    // as a step begins, not each time a player would receive priority.
    if gx_state::mutant::on("triggers-wait-for-next-step")
        && cx.top().is_some_and(|t| t.kind == FrameKind::Priority)
    {
        return Ok(None);
    }
    // Engine point (CR 509.2a): the triggers of a declaration of blockers are
    // not put on the stack in that step; they wait for the next one.
    if cx.g.regions().turn_plan.cursor == super::step::id::BLOCKERS
        && gx_state::mutant::on("block-triggers-wait-for-damage")
    {
        return Ok(None);
    }
    // The frame is its header: the order is read from the pending area
    // each time (D1; W4B-10).
    cx.push(FrameKind::TriggerOrder, 0, &[])?;
    Ok(Some(Flow::Continue))
}

/// The reference of the next ability put on the stack: the lowest free slot, a word at a time (08
/// "Placement").
pub(super) fn free_slot<G: GameStore>(g: &mut G) -> Result<ObjRef, StepError> {
    let r = g.regions();
    let slot = (r.free.iter().enumerate())
        .find_map(|(k, &w)| (w != 0).then(|| 32 * k + w.trailing_zeros() as usize))
        .filter(|&i| i < r.slots.len())
        .ok_or(StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::TrigSlot,
            need: 1,
            free: 0,
        }))?;
    Ok(ObjRef {
        slot: slot as u16,
        incarnation: r.slots.get(slot).map_or(0, |s| s.incarnation),
    })
}

/// Puts pending row `row` on the stack (CR 603.3): `PushAbility` of a new
/// object on the lowest free slot, controlled by the row's controller,
/// naming its source and ability, then `TriggerPut` of the row (329-F13).
/// One batch.
fn put_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<(), StepError> {
    let p = {
        let r = cx.g.regions();
        r.pending.get(row).copied().ok_or(StepError::OutOfRange)?
    };
    // A stub row's `ability` is an index on its source, never a routine id.
    // Only a compiled row has a target stage.
    let mut p = p;
    // A delayed or reflexive trigger (CR 603.7, 603.12) names its effect
    // routine below `ABILITY_RECORD`: it goes on the stack as a compiled
    // trigger, so it resolves through the program's row and takes targets.
    let record = p.ability & gx_view::trig_index::ABILITY_RECORD != 0
        && p.flags
            & (gx_state::event::emit::pflag::DELAYED | gx_state::event::emit::pflag::REFLEXIVE)
            != 0;
    if record {
        p.ability &= !gx_view::trig_index::ABILITY_RECORD;
    }
    let program = record || p.flags & gx_state::event::emit::pflag::PROGRAM != 0;
    // CR 603.3d: a trigger with a target that has no legal choice is
    // removed; one with targets chooses them once it is on the stack.
    if program && !targets::viable(cx, p.ability, (p.controller, p.source))? {
        return drop_row(cx, row);
    }
    let obj = free_slot(cx.g)?;
    // With no mark open nothing journals, so no write can stall on undo
    // bytes: what the three writes can still refuse is checked up front (the
    // row is pending, the slot is free, the frame's pc is in range) and they
    // run with no savepoint, which would journal and zero-fill every one
    // (329-F11).
    // The mark of an ability with no choice can stall on a full pool.
    // So can that of one whose duration ended while it waited (CR 611.2b).
    let none = {
        let r = cx.g.regions();
        super::step::none_used(r.links_free, r.links.len())
    };
    let prog = cx.env.derive.prog;
    let may = program && prog.rare() & gx_prog::rare::LINKED != 0;
    let marks = if none && !may {
        None
    } else {
        let linked = || targets::compiled(prog, p.ability).is_some_and(|t| t.effect.is_linked());
        let made = crate::chosen::made_unlinked(cx.g, p.source, may, linked);
        let over = if none {
            0
        } else {
            while_over::waited(cx.g, p.source, p.batch)
        };
        (made.is_some() || over != 0).then_some((made, over))
    };
    let r = cx.g.regions();
    if !r.mb.is_open() && p.group_at == 0 && marks.is_none() {
        let used = r
            .pending_free
            .get(row / 32)
            .is_some_and(|w| w & (1 << (row % 32)) == 0);
        let pc_in = f.at as usize + gx_state::event::emit::frame::PC + 2 <= r.frames.len();
        if !used || !pc_in {
            return Err(StepError::OutOfRange);
        }
        return put_rows(cx, f, row, obj, &p, (program, marks));
    }
    // The rows and the stage write are all or
    // nothing (D4): a stall on the second leaves no `TriggerPut` behind.
    // One savepoint (or mark) per trigger put, never per event.
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(super::stall)?;
    if let Err(e) = put_rows(cx, f, row, obj, &p, (program, marks)) {
        undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
        return Err(e);
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m).map_err(|e| StepError::from(EmitError::Mark(e)))
}

/// [`put`]'s rows, in order: `PushAbility`, `TriggerPut`, then the target
/// stage when the ability has targets.
fn put_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    obj: ObjRef,
    p: &gx_state::store::d08_triggers::Pending,
    (program, marks): (bool, Option<Marked>),
) -> Result<(), StepError> {
    let b = cx.batch()?;
    // CR 603.3b: what triggers from here until the round's last trigger is
    // on the stack waits for the next round.
    if bound_word(cx, f) & BOUND_SET == 0 {
        cx.set(f.at as usize + BOUND_AT, 4, BOUND_SET | u64::from(b))?;
        super::priority::triggers_put(cx, f.below)?;
    }
    // A compiled trigger's object says so: its `stack_ability` is a routine
    // id, never resolved as a stub's index.
    let push = Event::new(K::PushAbility, b)
        .with_seat(p.controller)
        .with_a(obj.to_u32())
        .with_b(p.source)
        .with_c(u32::from(p.ability))
        .with_flags(if program {
            gx_state::event::push_ability::PROGRAM_FLAG
        } else {
            0
        });
    let r = cx.emit_with(&push, &[])?;
    // The row's LKI references pass to the object (D17, CR 608.2h; F14).
    let tp = Event::new(K::TriggerPut, b)
        .with_a(r.to_u32())
        .with_c(row as u32)
        .with_cause(trig_put::PUT);
    cx.emit_with(&tp, &[])?;
    if let Some(marks) = marks {
        mark(cx, r.to_u32(), p, marks, b)?;
    }
    if p.defending() != 0 {
        keep_moved(cx, r, p.defending(), b)?;
    }
    if program && let Some(t) = targets::trigger_of(cx, p.ability) {
        // CR 603.3c, 700.2a: a modal trigger chooses its mode first, even
        // with no target of its own; 603.3d: then it chooses its targets.
        let pc = if t.effect.modes > 0 && !gx_state::mutant::on("modal-trigger-skips-mode-stage") {
            targets::MODE_PC
        } else if t.effect.targets.is_empty() {
            return Ok(());
        } else {
            targets::BASE
        };
        cx.set_pc(f.at, pc)?;
    }
    Ok(())
}

/// What is kept beside a trigger put on the stack: the copy effect ([`crate::chosen::made_unlinked`]) and its
/// durations that are over.
type Marked = (Option<u16>, u16);

/// Writes `marks` on the ability `obj` that was the trigger `p`: the copy effect its source was under, when it
/// is linked to nothing the source had before (CR 607.5), and its durations that are over (CR 611.2b).
#[cold]
#[inline(never)]
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    p: &gx_state::store::d08_triggers::Pending,
    (made, over): Marked,
    b: u16,
) -> Result<(), StepError> {
    if let Some(effect) = made {
        cx.emit_with(&crate::chosen::unlinked_row(obj, effect, b), &[])?;
    }
    if over != 0 {
        let from = (p.source, p.batch, over);
        while_over::put::<J, L, G>((&mut *cx.g, &mut *cx.d, &mut *cx.log), obj, from, b)?;
    }
    Ok(())
}

/// CR 508.5, 508.7a: the attack that trigger `o` was made for was moved while it waited to be put,
/// so `kept` (seat + 1) is not its defending player any more.
fn keep_moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    kept: u8,
    batch: u16,
) -> Result<(), StepError> {
    use super::combat::defended;
    let Some((o, attacker)) = defended::kept_for(cx.g, o.slot) else {
        return Ok(());
    };
    let seat = defended::defending_of_source(cx.g, attacker);
    if seat != gx_prog::filter::NO_DEFENDING && seat + 1 != kept {
        let mut ev = defended::keep(o, seat);
        ev.batch = batch;
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// Engine point (CR 800.4d): wrong, a departed seat's pending triggers are
/// kept: its departure leaves them, and the ordering stage puts them on the
/// stack instead of dropping them.
pub(super) fn departed_kept() -> bool {
    gx_state::mutant::on("departed-triggers-kept")
}

/// A decision of this frame was withdrawn because a player left the game (13
/// "Leave"; `left`: its answerer): at a target stage the ability ceased with
/// its controller (CR 800.4a), so the frame goes back to ordering; the
/// ordering stage itself drops the left seat's rows (800.4d) when it runs. An
/// ability whose targets another player chooses stays while its controller is
/// in the game: somebody else is asked (800.4g, [`chooser`]).
pub(super) fn withdrawn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    left: bool,
) -> Result<(), StepError> {
    let ceased = match chooser::controller(cx, f) {
        Some(ctl) => cx.live_mask() >> (ctl & 7) & 1 == 0,
        None => left,
    };
    if ceased && f.pc >= targets::MODE_PC {
        chooser::done(cx, f)?;
        cx.set_pc(f.at, 0)?;
    }
    Ok(())
}

/// The `TriggerOrder` frame's handler (CR 603.3b).
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    if f.pc >= targets::MODE_PC {
        return match targets::stage(cx, f)? {
            targets::Stage::Ask(seat) => Ok(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            })),
            targets::Stage::Removed | targets::Stage::Moved => Ok(Flow::Continue),
            targets::Stage::Done => cx.set_pc(f.at, 0).map(|()| Flow::Continue),
        };
    }
    let word = bound_word(cx, f);
    let c = census(cx, bound_of(word));
    if c.held && word & BOUND_HELD == 0 {
        cx.set(f.at as usize + BOUND_AT, 4, word | BOUND_HELD)?;
    }
    if let Some(row) = c.departed {
        if departed_kept() {
            put_row(cx, f, row)?;
        } else {
            drop_row(cx, row)?;
        }
        return Ok(Flow::Continue);
    }
    // CR 610.3, 610.3d: "until" returns are done, together, before any
    // trigger is placed; none is ordered or put on the stack.
    if c.once && until::returns(cx)? {
        return Ok(Flow::Continue);
    }
    match placing(cx, &c) {
        // The round is done: what triggered while it ran is the next one.
        None if c.held => {
            cx.set(f.at as usize + BOUND_AT, 4, 0)?;
            Ok(Flow::Continue)
        }
        None => {
            cx.pop()?;
            Ok(Flow::Continue)
        }
        Some((_, 1, row)) => {
            put_row(cx, f, row)?;
            Ok(Flow::Continue)
        }
        Some((seat, _, _)) => Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::TriggerOrder,
        })),
    }
}

/// Answers a `TriggerOrder` decision: `ORDER | row` puts that row next. The
/// row must be pending and the deciding seat's (checked before any write).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if f.pc >= targets::MODE_PC {
        return targets::resume(cx, f, action);
    }
    if class_of(action) != class::ORDER {
        return Err(StepError::OutOfRange);
    }
    let row = (action & 0x00ff_ffff) as usize;
    let ok = {
        let r = cx.g.regions();
        used(r.pending_free, r.pending.len()).any(|i| i == row)
            && r.pending.get(row).is_some_and(|p| p.controller == d.seat)
    };
    if !ok {
        return Err(StepError::OutOfRange);
    }
    put_row(cx, f, row)
}

/// The decision's legal list: `ORDER | row` for each of the placing seat's
/// pending rows, ascending (canonical order, 04 "Legal lists"). At a target
/// stage it is the target's candidates. A view-pool capacity stall is
/// returned, so `step` and `apply` count it (D5).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if f.pc >= targets::MODE_PC {
        if kind == DecisionKind::Choose {
            targets::enumerate(cx, f, sink)?;
        }
        return Ok(());
    }
    if kind != DecisionKind::TriggerOrder {
        return Ok(());
    }
    // The listing follows a census (a decision is posed by `run`, and no event
    // is emitted before it is answered): a row waits only if it found one.
    let word = bound_word(cx, f);
    let bound = if word & BOUND_HELD != 0 {
        bound_of(word)
    } else {
        None
    };
    if let Some(seat) = placing_seat(cx, bound) {
        rows_of(cx, seat, bound, sink);
    }
    Ok(())
}

/// The seat [`placing`] names, from one pass that only ORs each used row's
/// controller bit (no counts, no lowest row): the listing's first step.
fn placing_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bound: Option<u16>,
) -> Option<u8> {
    let n = cx.layout_seats();
    let live = cx.live_mask();
    let r = cx.g.regions();
    let mut has = 0u32;
    for i in used(r.pending_free, r.pending.len()) {
        if let Some(p) = r.pending.get(i)
            && !row_held(bound, p.batch)
        {
            has |= 1 << (p.controller & 15);
        }
    }
    let active = r
        .header
        .seat_fields
        .get(core::mem::offset_of!(SeatHeader, active))
        .copied()
        .unwrap_or(0);
    let has = has & u32::from(live);
    apnap(active, live, n).find(|&s| has & (1 << (s & 15)) != 0)
}

/// Stages from row `n` a `DelayedEnd` for every delayed record whose
/// `expires` turn is this turn or earlier (0xFFFF: none), or that can't trigger
/// any more ([`spent`]); returns the new row count. A free-mask word at a time: a game with no delayed record
/// pays one word test per 32 rows, once per cleanup.
pub(super) fn expire_delayed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
) -> Result<usize, StepError> {
    end_delayed(cx, n, When::Cleanup)
}

/// Stages from row `n` a `DelayedEnd` for every delayed record that lasts
/// "until your next turn" (`link::UNTIL_TURN`) and whose controller is `seat`,
/// whose turn begins now (CR 611.2a, 603.7); returns the new row count.
pub(super) fn expire_until_turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    seat: u8,
) -> Result<usize, StepError> {
    if gx_state::mutant::on("delayed-until-turn-lasts") {
        return Ok(n);
    }
    end_delayed(cx, n, When::TurnBegins(seat))
}

/// Stages from row `n` a `DelayedEnd` for every delayed record made for "this combat", which ends now
/// (CR 511.3, 603.7b); returns the new row count.
pub(super) fn expire_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
) -> Result<usize, StepError> {
    let r = cx.g.regions();
    if super::step::none_used(r.delayed_free, r.delayed.len()) {
        return Ok(n);
    }
    end_delayed(cx, n, When::CombatEnds)
}

/// When [`end_delayed`] runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum When {
    /// A turn is cleaned up (CR 514.2).
    Cleanup,
    /// The turn of this seat begins (CR 611.2a).
    TurnBegins(u8),
    /// A combat phase ends (CR 511.3).
    CombatEnds,
}

/// Whether record `d` ends `at` a point of turn `turn`.
fn ends_at(
    prog: &dyn gx_view::derive::Program,
    d: &gx_state::store::d08_triggers::Delayed,
    at: When,
    (turn, active): (u32, u8),
) -> bool {
    let before = |t: u32| d.expires != u16::MAX && u32::from(d.expires) < t;
    // Engine point (CR 511.3, 603.7b): wrong, one for this combat lasts into another.
    let combat = d.expires == gx_prog::delayed::COMBAT_ENDS
        && !gx_state::mutant::on("delayed-this-combat-lasts");
    // CR 611.2a, 514.2: "until the end of your next turn" ends as the first turn of its controller after the
    // one it is made in (`expires`) is cleaned up.
    if d.flags & crate::trigger::link::UNTIL_TURN != 0 && d.expires != u16::MAX {
        // Engine points: wrong, it ends as that turn begins; the turn it is made in is that turn.
        let begins = gx_state::mutant::on("delayed-next-end-is-its-beginning");
        let this = gx_state::mutant::on("delayed-next-end-is-this-turns");
        return match at {
            When::Cleanup => active == d.controller && (this || before(turn)),
            When::TurnBegins(seat) => begins && seat == d.controller,
            When::CombatEnds => false,
        };
    }
    match at {
        // CR 725.1d: one of a combat phase that is over in any way never lasts past the turn.
        When::Cleanup => combat || before(turn + 1) && !hears_the_ends(prog, d),
        // The last turn is over as the next one begins, and is not yet at its own clean-up step.
        When::TurnBegins(seat) => {
            before(turn) || d.flags & crate::trigger::link::UNTIL_TURN != 0 && d.controller == seat
        }
        When::CombatEnds => combat,
    }
}

/// Whether delayed record `row` can't trigger any more. One that triggers only while it holds something
/// (`cond::HOLDS`) and holds nothing now would wait for the rest of the game: an object that left is
/// never the same again (CR 400.7, 603.4). One that waits for a turn (`cond::ITS_TURN`) ends with it.
fn spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> bool {
    let Some(d) = cx.g.regions().delayed.get(row).copied() else {
        return false;
    };
    if d.subject_filter & gx_prog::delayed::PROGRAM == 0 {
        return false;
    }
    let c = cx.env.derive.prog.trigger_cond(d.routine);
    match c.kind {
        gx_prog::spell::cond::HOLDS => {
            d.flags & crate::trigger::link::HELD != 0
                && !crate::trigger::held::any_left(cx.g, row as u16)
        }
        gx_prog::spell::cond::ITS_TURN => crate::trigger::its_turn::over(cx.g, &d, &c),
        _ => false,
    }
}

/// Whether delayed record `d` waits for a player to lose control of an object: an ability that lasts for the turn
/// looks back in time, so it hears what the control effects that end with it bring about (CR 603.10d, 514.2;
/// ruling of 2025-06-06). It ends as the next turn begins.
fn hears_the_ends(
    prog: &dyn gx_view::derive::Program,
    d: &gx_state::store::d08_triggers::Delayed,
) -> bool {
    // Engine point (CR 603.10d): wrong, it is gone before control changes.
    d.subject_filter & gx_prog::delayed::PROGRAM != 0
        && !gx_state::mutant::on("loss-of-control-as-the-turn-ends-unheard")
        && (prog.trigger_by_routine(d.routine))
            .is_some_and(|t| t.on == gx_prog::spell::On::ControlChange)
}

/// The one scan: it ends the records that end `at` that point ([`ends_at`]), and at a cleanup the [`spent`] ones.
fn end_delayed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut n: usize,
    at: When,
) -> Result<usize, StepError> {
    let words = cx.g.regions().delayed_free.len();
    let prog = cx.env.derive.prog;
    for w in 0..words {
        let (mut used, turn) = {
            let r = cx.g.regions();
            let free = r.delayed_free.get(w).copied().unwrap_or(u32::MAX);
            (!free, (r.turn_plan.turn_no, r.turn_plan.active))
        };
        while used != 0 {
            let row = 32 * w + used.trailing_zeros() as usize;
            used &= used - 1;
            let spent = at == When::Cleanup && spent(cx, row);
            let (ends, held) = cx.g.regions().delayed.get(row).map_or((false, false), |d| {
                (
                    ends_at(prog, d, at, turn),
                    d.flags & crate::trigger::link::HELD != 0,
                )
            });
            if ends || spent {
                super::step::stage(cx, n, Event::new(K::DelayedEnd, 0).with_c(row as u32))?;
                n += 1;
                if held {
                    let r = cx.g.regions();
                    crate::trigger::held::end_rows(r.links, r.links_free, row as u16, |ev| {
                        let slot = cx.env.staged.get_mut(n).ok_or_else(|| {
                            StepError::Stall(gx_state::journal::CapacityExceeded {
                                what: gx_state::journal::Capacity::StagedRows,
                                need: n as u32 + 1,
                                free: n as u32,
                            })
                        })?;
                        *slot = ev;
                        n += 1;
                        Ok::<(), StepError>(())
                    })?;
                }
            }
        }
    }
    Ok(n)
}
