//! `gx-core::control::priority`: Priority, pass counter, apply_run (CR 117, 733).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [116, 117](../../../../docs/rules/116-117-special-actions-priority.md); APNAP from [13](../../../../docs/hld/13-multiplayer.md).
//!
//! The `Priority` frame's handler, in order:
//!
//! 1. **Departures** (CR 117.4, 800.4): a seat that left since the frame
//!    last looked is taken out of the frame's `live` mask, and the pass
//!    counter drops by one if that seat had passed in this run of passes
//!    (the `passes` seats before the holder in turn order). So a seat that
//!    passed and then left never ends the round early. A holder that leaves
//!    after everyone else has passed has not passed either: priority goes on
//!    to the next seat (800.4a), whose pass completes the round.
//! 2. When the pass counter reaches the live seat count (117.4): with an
//!    empty stack the frame pops and the step ends (500.2); otherwise the
//!    counter resets and a `Resolve` frame is pushed for the top object.
//!    This is checked before the holder is replaced, so a departed holder
//!    at the end of a round costs no `PriorityTo` (F14).
//! 3. A holder that has left the game hands priority on (800.4).
//! 4. With the loop-done flag clear, CR 117.5's loop ([`before_priority`]):
//!    a hook that pushes a frame (`Sba`, `TriggerOrder`) returns its flow,
//!    and the hooks run again when that frame pops; only when both are
//!    idle is the flag set (704.3, 603.3).
//! 5. A `Priority` decision for the holder (the store header's `priority`
//!    byte, written by `PriorityTo`).
//!
//! A pass adds one to the counter, clears the loop-done flag (117.5 runs
//! before every priority) and moves priority to the next live seat in turn
//! order (117.3d): one 4-byte `FrameSet` and one `PriorityTo`. The counter
//! is kept as passes, never a per-seat set (04 "Decisions").

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority, FrameResolve};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, class_of, code};

const H: usize = FrameHeader::SIZE;
const PASSES: usize = offset_of!(FramePriority, passes);
const LIVE: usize = offset_of!(FramePriority, live);
const FLAGS: usize = offset_of!(FramePriority, flags);
// `passes`, `live` and `flags` are written as one word from `passes`
// (04-frame-priority.toml): a layout change that breaks that fails here.
const _: [(); 1] = [(); (LIVE == PASSES + 1 && FLAGS == PASSES + 2) as usize];
const HOLDER: usize = offset_of!(SeatHeader, priority);

/// `Priority` frame flag bits (04-frame-priority.toml `flags`).
pub mod flag {
    /// CR 117.5's loop has run since the last action or resolution.
    pub const LOOP_DONE: u8 = 1;
    /// Last CR 117.5 loop ended after a quiet SBA pass (`sba::QUIET`): a pass
    /// must re-run the loop before the next seat gets priority (CR 704.3).
    pub const RECHECK_SBA: u8 = 2;
}

/// The seats in APNAP order from `start` (CR 101.4; 13 "APNAP"): turn order
/// from `start`, seats not in `live` left out. A rotate and a mask.
pub fn apnap(start: u8, live: u8, n: usize) -> impl Iterator<Item = u8> {
    (0..n)
        .map(move |k| ((start as usize + k) % n.max(1)) as u8)
        .filter(move |&s| live & (1 << s) != 0)
}

/// The first live seat at or after `from` in turn order, or `from` when none is live.
pub fn first_live(from: u8, live: u8, n: usize) -> u8 {
    apnap(from, live, n).next().unwrap_or(from)
}

/// The next live seat after `from` in turn order (CR 117.3d), or `from`.
pub fn next_live(from: u8, live: u8, n: usize) -> u8 {
    let after = ((from as usize + 1) % n.max(1)) as u8;
    first_live(after, live, n)
}

/// The priority holder (the store header's `priority` byte, CR 117.3).
pub fn holder<G: EmitStore>(g: &mut G) -> u8 {
    g.regions()
        .header
        .seat_fields
        .get(HOLDER)
        .copied()
        .unwrap_or(0)
}

/// Pushes a `Priority` frame with the counter at zero, the live seats
/// recorded, and gives priority to `to` (`PriorityTo` only when the holder
/// changes; CR 117.3a, 117.3b).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
) -> Result<u16, StepError> {
    if holder(cx.g) != to {
        give(cx, to)?;
    }
    let mut body = [0u8; FramePriority::SIZE - H];
    let live = cx.live_mask();
    if let Some(b) = body.get_mut(LIVE - H) {
        *b = live;
    }
    cx.push(FrameKind::Priority, 0, &body)
}

fn give<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    Ok(())
}

/// Wrong engine (CR 734.2): priority goes to the seat after `seat` once its
/// reversed action is undone.
#[cold]
pub(super) fn pass_after_reversal<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    let (live, n) = (cx.live_mask(), cx.seats());
    give(cx, next_live(seat, live, n))
}

/// CR 117.5, run before each priority: SBAs (704.3), then triggered
/// abilities put on the stack (603.3), repeated until neither happens. A
/// hook that has work pushes its frame and returns `Some(flow)`; the
/// `Priority` frame then runs this again when that frame pops, and sets its
/// loop-done flag only when both hooks return `None`.
///
/// After an `Sba` pass that performed nothing (the frame's
/// [`sba::QUIET`](super::sba::QUIET) mark) the SBA check is skipped and the
/// mark is left set: when the trigger hook is idle too, [`run`] clears it in
/// the one write that sets the loop-done flag; when the trigger hook pushes a
/// frame, the mark is cleared here, so the run after that frame pops checks
/// state-based actions again (CR 704.3). A caller that neither runs the
/// trailing write nor pops the frame clears a mark left set itself.
pub fn before_priority<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    // CR 401.5: a seat that may look at its library's top card learns it.
    super::cast::origin::top_permit::look(cx)?;
    if let Some(flow) = sba_hook(cx)? {
        return Ok(Some(flow));
    }
    // Engine point (CR 508.2b): the attackers' triggers wait until the active
    // seat has had priority.
    let flow = if (attack_triggers_after_priority_point()
        && cx.g.regions().turn_plan.cursor == super::step::id::ATTACKERS
        && holder(cx.g) == super::step::active(cx.g))
        || triggers_wait_for_a_pass(cx)
    {
        None
    } else {
        trigger_hook(cx)?
    };
    if flow.is_some() {
        clear_quiet_below(cx)?;
    }
    Ok(flow)
}

/// Engine point (CR 117.2a): wrong, a waiting trigger goes on the stack only
/// once the priority holder has passed, not each time a player would receive
#[inline(always)]
fn attack_triggers_after_priority_point() -> bool {
    gx_state::mutant::on("attack-triggers-after-priority")
}

#[inline(always)]
fn triggers_wait_for_a_pass_point() -> bool {
    gx_state::mutant::on("triggers-wait-for-a-pass")
}

/// priority. Debug builds only: in release the call folds to `false`.
#[inline(always)]
fn triggers_wait_for_a_pass<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    triggers_wait_for_a_pass_point()
        && cx
            .top()
            .filter(|t| t.kind == FrameKind::Priority)
            .is_some_and(|t| cx.read(t.at as usize + PASSES, 1) == 0)
}

/// The trigger hook pushed its frame over the `Priority` frame: a quiet mark
/// the SBA hook skipped on is cleared, so the loop checks state-based actions
/// again once the trigger frame pops (CR 117.5, 704.3). Off the hot path: a
/// pushed frame costs far more than the read.
#[cold]
#[inline(never)]
fn clear_quiet_below<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let Some(below) = cx.top().map(|t| t.below) else {
        return Ok(());
    };
    if cx
        .frame(below)
        .is_none_or(|p| p.kind != FrameKind::Priority)
    {
        return Ok(());
    }
    let at = below as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    if fl & super::sba::QUIET != 0 {
        cx.set(at, 1, (fl & !super::sba::QUIET) as u64)?;
    }
    Ok(())
}

/// Clears the loop-done flag in `fl` (the flags byte at `at`, unchanged
/// since it was read) so CR 117.5's loop runs again once the pushed frame
/// pops; a byte that already has it clear (every call from [`run`]) is not
/// written again.
fn loop_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    fl: u8,
) -> Result<(), StepError> {
    if fl & flag::LOOP_DONE != 0 {
        cx.set(at, 1, (fl & !flag::LOOP_DONE) as u64)?;
    }
    Ok(())
}

/// Hook into the `Sba` frame (09 "Flow", CR 117.5, 704.3): with the
/// `Priority` frame on top, gather; when an SBA check has candidates, push
/// the `Sba` frame and clear the loop-done flag, so CR 117.5's loop runs
/// again once the pass pops. After a pass that performed nothing (the
/// frame's `sba::QUIET` mark) the check is skipped and the mark left set
/// for the caller: [`before_priority`] and [`run`] clear it, and
/// `turn_end::finish_priority` pops the frame with it.
pub(super) fn sba_hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    use super::sba;
    let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) else {
        return Ok(None);
    };
    let at = top.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    // A split departure's owed rest lands before anyone gets priority
    // (13 "Split departure"); nothing owed costs the left-mask read.
    if super::leave::leave_rest(cx)? {
        cx.set(at, 1, (fl & !(sba::QUIET | flag::LOOP_DONE)) as u64)?;
        return Ok(Some(Flow::Continue));
    }
    if fl & sba::QUIET != 0 {
        return Ok(None);
    }
    // CR 611.2b: a "for as long as" duration whose condition lapsed ends before
    // the check (one free-mask scan while no effect is live). A batch that
    // waits in a `Replace` frame runs the loop again once it pops.
    if super::step::end_durations(cx, top.at, gx_view::ce::Point::Check)? {
        cx.set(at, 1, (fl & !flag::LOOP_DONE) as u64)?;
        return Ok(Some(Flow::Continue));
    }
    if let Some(flow) = super::ascend::hook(cx)? {
        return Ok(Some(flow));
    }
    if let Some(flow) = super::daynight::hook(cx)? {
        return Ok(Some(flow));
    }
    // Engine point (CR 117.2d): the state checks before priority run only
    // while the stack holds an object.
    if (gx_state::mutant::on("sba-check-needs-stack") && stack_top(cx.g).is_none())
        || !sba::check(cx)?
    {
        return Ok(None);
    }
    loop_again(cx, at, fl)?;
    Ok(Some(Flow::Continue))
}

/// Hook into the `TriggerOrder` frame (08 "Placement"): state triggers
/// pend, then pending triggers go on the stack in APNAP order (CR 603.3b).
fn trigger_hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    super::trigger::hook(cx)
}

/// The top object of the stack (CR 117.7, 405.5).
#[inline]
pub(super) fn stack_top<G: EmitStore>(g: &mut G) -> Option<(ObjRef, u8)> {
    stack_end(g, false)
}

/// The first triggered ability of a round is put on the stack over the `Priority` frame at `below` (CR 117.5,
/// 603.3b): the passes made before count no more, so everybody still in the game can respond to it before it
/// resolves. Nobody passes until the round is over, so once is enough.
/// That is our reading of CR 117.4, which doesn't spell this case out. Only a departure or a state-based action in
/// the middle of a round leaves passes to forget: a cast or an activation has reset them already.
#[cold]
#[inline(never)]
pub(super) fn triggers_put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    below: u16,
) -> Result<(), StepError> {
    let at = usize::from(below) + PASSES;
    // Engine point (CR 117.4): wrong, the passes from before the ability count for it.
    if cx
        .frame(below)
        .is_some_and(|p| p.kind == FrameKind::Priority)
        && cx.read(at, 1) != 0
        && !gx_state::mutant::on("passes-outlast-a-new-trigger")
    {
        cx.set(at, 1, 0)?;
    }
    Ok(())
}

/// The top object of the stack, or its bottom one when `bottom`.
#[inline]
fn stack_end<G: EmitStore>(g: &mut G, bottom: bool) -> Option<(ObjRef, u8)> {
    let r = g.regions();
    let seg = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let slot = *if bottom { seg.last() } else { seg.first() }?;
    let s = r.slots.get(slot as usize)?;
    Some((
        ObjRef {
            slot,
            incarnation: s.incarnation,
        },
        s.controller(),
    ))
}

/// CR 117.4 with a non-empty stack: the counter resets, the loop runs again
/// after the resolution (117.5) and a `Resolve` frame is pushed for the top
/// object (its handler lands with 05; `step` halts at it until then).
fn resolve_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    top: ObjRef,
    ctl: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    cx.set(at + PASSES, 1, 0)?;
    cx.set(at + FLAGS, 1, 0)?;
    push_resolve(cx, top, ctl)
}

/// Pushes the `Resolve` frame for stack object `top`.
pub(super) fn push_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: ObjRef,
    ctl: u8,
) -> Result<(), StepError> {
    let (k, m, routine) = {
        let prog = cx.env.derive.prog;
        // The routine the `Resolve` frame runs, found the same way.
        let slot = cx.g.regions().slots.get(top.slot as usize).copied();
        let spell = slot
            .as_ref()
            .and_then(|s| super::resolve::effect_of(prog, s));
        // A spell's routine rides in the frame: the spell may leave the stack
        // while it resolves (CR 608.2, "exile this spell"), and the frame
        // still runs the rest of its text (`resolve::fused::departed`).
        let routine = slot.as_ref().map_or(0, |s| {
            if s.stack_source == 0 {
                s.stack_ability
            } else {
                0
            }
        });
        match spell {
            Some(sp) => (
                usize::from(super::resolve::splice::regs(cx.g, prog, top, sp.regs) >> 4),
                object_targets(cx, prog, &sp, top),
                routine,
            ),
            None => (0, 0, 0),
        }
    };
    let mut body = [0u8; FrameResolve::SIZE - H];
    let o = offset_of!(FrameResolve, obj) - H;
    if let Some(b) = body.get_mut(o..o + 4) {
        b.copy_from_slice(&top.to_u32().to_le_bytes());
    }
    if let Some(b) = body.get_mut(offset_of!(FrameResolve, ctl) - H) {
        *b = ctl;
    }
    let r = offset_of!(FrameResolve, routine) - H;
    if let Some(b) = body.get_mut(r..r + 2) {
        b.copy_from_slice(&routine.to_le_bytes());
    }
    // The set tail and the target LKI tail are zeroed by the push (body
    // shorter than the frame).
    let s = cx.g.regions().slots.len();
    cx.push_sized(
        FrameKind::Resolve,
        super::resolve_size(s, k, m),
        0,
        0,
        &body,
    )?;
    Ok(())
}

/// The target LKI entries `o`'s `Resolve` frame carries: one past the last
/// object-capable target (a spec with `zones != 0`) among its chosen targets,
/// at most 8, and 0 when it has none (04-frame-resolve-lki.toml; CR 608.2h).
/// Target `i` keeps its index in the object's targets run and its own
/// register whichever mode ran (05 "Modes and their targets"), so run word
/// `i` is spec `i`.
fn object_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &dyn gx_view::derive::Program,
    spell: &gx_prog::spell::Spell<'_>,
    o: ObjRef,
) -> usize {
    let run = {
        let r = cx.g.regions();
        r.slots
            .get(o.slot as usize)
            .and_then(|s| gx_state::event::stack_word::run(s.targets_at))
            .map_or(0, |(_, n)| n)
    };
    let n = run.min(8).min(spell.targets.len());
    if n == 0 {
        return 0;
    }
    let picked = super::cast::modes::range_with(cx.g, prog, spell, o, cx.env.has_casting);
    let mut m = 0;
    for (i, spec) in spell.targets.iter().enumerate().take(n) {
        if spec.zones != 0 && picked.has(i) {
            m = i + 1;
        }
    }
    m
}

/// Whether `seat` is in `mask` (no shift past the width).
fn has(mask: u8, seat: u8) -> bool {
    super::choose::has(mask, seat)
}

/// The pass counter after the seats in `gone` left: each departed seat
/// among the `passes` seats before the holder `h` in turn order (over the
/// round's `live`) had passed, and no longer counts (CR 117.4, 800.4).
pub fn passes_after(passes: u8, live: u8, gone: u8, h: u8, n: usize) -> u8 {
    let n = n.max(1);
    let mut left = passes;
    let mut lost = 0u8;
    let mut s = h as usize % n;
    for _ in 0..n {
        if left == 0 {
            break;
        }
        s = (s + n - 1) % n;
        if has(live, s as u8) {
            left -= 1;
            lost += u8::from(has(gone, s as u8));
        }
    }
    passes.saturating_sub(lost)
}

/// The frame's `passes` and `flags` bytes after [`departures`] (read with
/// `live` from one slice of the frame bytes; the layout assert above pins
/// the three contiguous).
#[derive(Clone, Copy)]
struct Word {
    passes: u8,
    flags: u8,
}

/// Step 1 of the handler: brings the frame's `live` and pass counter up to
/// date with seats that left, and clears the loop-done flag so CR 117.5's
/// loop runs before anyone gets priority after a departure (800.4a; F27);
/// returns the counter and the flags byte as they now stand. All three are
/// read from one slice of the frame bytes and written in the one 4-byte
/// `FrameSet`. The departure also clears the
/// [`sba::QUIET`](super::sba::QUIET) mark: it says a pass found nothing in a
/// state the departure has changed (a pass withdrawn by the departure pops
/// quiet), so the next check must run (CR 704.3, 800.4a).
fn departures<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    live: u8,
    h: u8,
) -> Result<Word, StepError> {
    let [passes, was, flags] = {
        let r = cx.g.regions();
        match r.frames.get(at + PASSES..at + FLAGS + 1) {
            Some(&[p, l, f]) => [p, l, f],
            _ => return Err(StepError::BadFrame(at as u16)),
        }
    };
    let gone = was & !live;
    if gone == 0 {
        return Ok(Word { passes, flags });
    }
    departed(cx, at, (passes, was), (live, h))
}

/// [`departures`] once a seat has left: `passes` and `was` are the frame's counter and mask, `live` the
/// seats left and `h` who had priority.
#[cold]
#[inline(never)]
fn departed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (passes, was): (u8, u8),
    (live, h): (u8, u8),
) -> Result<Word, StepError> {
    let gone = was & !live;
    let w = cx.read(at + PASSES, 4) as u32;
    let n = cx.seats();
    let p = match passes_after(passes, was, gone, h, n) {
        // CR 800.4a, 117.4: the holder left without a pass, so the next seat gets priority, and its earlier
        // pass counts no more; the others' stand.
        // Engine point: wrong, the leaver's priority counts as a pass.
        p if u32::from(p) >= live.count_ones()
            && has(gone, h)
            && !gx_state::mutant::on("leaver-with-priority-has-passed") =>
        {
            (live.count_ones() as u8).saturating_sub(1)
        }
        p => p,
    };
    let stale = u32::from(flag::LOOP_DONE | flag::RECHECK_SBA | super::sba::QUIET) << 16;
    let w = (w & !0xffff & !stale) | u32::from(p) | u32::from(live) << 8;
    cx.set(at + PASSES, 4, w as u64)?;
    Ok(Word {
        passes: p,
        flags: (w >> 16) as u8,
    })
}

/// The `Priority` frame's handler (CR 117.4, 117.5, 500.2); the steps are
/// in the module docs.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let live = cx.live_mask();
    let h = holder(cx.g);
    let Word { passes, flags: fl } = departures(cx, at, live, h)?;
    // CR 725.1, 725.2: a turn or combat being ended gives no priority.
    if super::turn_end::ending(cx) {
        return super::turn_end::finish_priority(cx);
    }
    // Engine point (CR 405.5): with an empty stack the step ends once all but
    // the last seat have passed.
    let early = gx_state::mutant::on("empty-stack-ends-before-last-pass")
        && passes > 0
        && u32::from(passes) + 1 == live.count_ones()
        && stack_top(cx.g).is_none();
    // Engine point (CR 117.4): a round of passes needs one pass more than
    // there are live seats.
    let round = live.count_ones() + u32::from(gx_state::mutant::on("round-needs-an-extra-pass"));
    if early || u32::from(passes) >= round {
        // Engine point (CR 117.7, 405.5): the bottom object resolves first.
        match stack_end(cx.g, gx_state::mutant::on("stack-resolves-bottom-first")) {
            Some((top, ctl)) => resolve_top(cx, f, top, ctl)?,
            None => cx.pop()?,
        }
        return Ok(Flow::Continue);
    }
    if !has(live, h) {
        let n = cx.seats();
        give(cx, next_live(h, live, n))?;
        return Ok(Flow::Continue);
    }
    // `fl` is the flags byte as `departures` left it: nothing since writes it.
    if fl & flag::LOOP_DONE == 0 {
        if let Some(flow) = before_priority(cx)? {
            return Ok(flow);
        }
        // Clear `QUIET` and set `LOOP_DONE` (CR 117.5, 704.3); remember a quiet
        // SBA pass in `RECHECK_SBA` so a pass still re-checks SBAs.
        let recheck = if fl & super::sba::QUIET != 0 {
            flag::RECHECK_SBA
        } else {
            0
        };
        let fl = (fl & !(super::sba::QUIET | flag::RECHECK_SBA)) | flag::LOOP_DONE | recheck;
        cx.set(at + FLAGS, 1, fl as u64)?;
        // CR 733.4, 104.4b: once per grant that follows a resolution.
        if passes == 0 && super::loops::check(cx)? {
            return Ok(Flow::Continue);
        }
    }
    Ok(Flow::Decide(Ask {
        seat: h,
        answerer: h,
        kind: DecisionKind::Priority,
    }))
}

/// Answers a priority decision (CR 117.3d, 601.2, 602.2, 116.2).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) == class::CAST {
        // CR 601.2: the Cast frame takes over; priority returns at 601.2i.
        return super::cast::begin(cx, d.seat, crate::legal::arg_of(action));
    }
    if matches!(class_of(action), class::MANA | class::ACTIVATE) {
        // CR 602.2, 605.3: the Activate frame takes over.
        let (slot, i) = super::activate::split(crate::legal::arg_of(action));
        return super::activate::begin(cx, d.seat, slot, i);
    }
    if class_of(action) == class::SPECIAL {
        let arg = crate::legal::arg_of(action);
        let (slot, kind) = super::land::split(arg);
        if u32::from(kind) == super::land::action::TURN_FACE_UP
            || u32::from(kind) == super::land::action::TURN_FACE_UP_BY_MANA
        {
            // CR 116.2b, 708.7: turning a face-down creature card face up without the stack.
            return super::special::turn_face_up(cx, f, d.seat, (slot, kind));
        }
        if u32::from(kind) == super::land::action::SUSPEND {
            // CR 116.2f, 702.62a: exiling a card with suspend without the stack.
            return super::special::suspend::act(cx, d.seat, slot);
        }
        if u32::from(kind) == super::land::action::FORETELL {
            // CR 116.2h, 702.143b: foretelling a card without the stack.
            return super::special::foretell::act(cx, d.seat, slot);
        }
        if let Some(given) = super::special::plot::way(kind) {
            // CR 116.2k, 702.170b: plotting a card without the stack.
            return super::special::plot::act(cx, d.seat, (slot, given));
        }
        if (super::land::action::UNLOCK_LEFT..=super::land::action::UNLOCK_RIGHT)
            .contains(&u32::from(kind))
        {
            // CR 116.2m, 709.5e: unlocking a Room's door without the stack.
            return super::special::room::act(cx, d.seat, slot, kind);
        }
        if u32::from(kind) == super::land::action::END_EFFECT {
            // CR 116.2c, 611.2a: paying for the end of an effect without the stack.
            return super::special::end_effect::act(cx, d.seat, slot);
        }
        // CR 116.2a, 305.1: a land is played without the stack.
        return super::land::play(cx, f, d.seat, arg);
    }
    if class_of(action) != class::PASS {
        return Err(StepError::OutOfRange);
    }
    resume_pass(cx, f, d, false)
}

/// Answers a priority pass (`class::PASS`, CR 117.3d). Keeps `LOOP_DONE` when
/// `clean` (no store write or pending trigger since the last CR 117.5 check)
/// and no quiet SBA pass (`RECHECK_SBA`) ran.
pub(super) fn resume_pass<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    clean: bool,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let w = cx.read(at + PASSES, 4) as u32;
    let (passes, old_fl) = ((w & 0xff) as u8, ((w >> 16) & 0xff) as u8);
    let recheck = !clean
        || (old_fl & flag::RECHECK_SBA != 0)
        || triggers_wait_for_a_pass_point()
        || attack_triggers_after_priority_point();
    let fl = if recheck {
        old_fl & !(flag::LOOP_DONE | flag::RECHECK_SBA)
    } else {
        old_fl
    };
    let live = (w >> 8) as u8;
    let skip = gx_state::mutant::on("pass-skips-seat");
    let w = (w & 0xff00_0000)
        | u32::from(passes.saturating_add(1 + u8::from(skip)))
        | u32::from(live) << 8
        | u32::from(fl) << 16;
    cx.set(at + PASSES, 4, w as u64)?;
    let live = cx.live_mask();
    let n = cx.seats();
    let to = next_live(d.seat, live, n);
    give(cx, if skip { next_live(to, live, n) } else { to })
}

/// The seat that receives priority once `seat` has cast a spell or activated
/// an ability (CR 117.3c): `seat` itself. Engine point (wrong): it goes to the
/// next seat in turn order. Read where a cast and an activation hand priority
/// back; in release the point folds away and this is `seat`.
#[inline(always)]
pub(super) fn after_cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> u8 {
    if gx_state::mutant::on("cast-passes-priority") {
        return next_live(seat, cx.live_mask(), cx.seats());
    }
    seat
}

/// CR 116.3, 117.5 after a special action: the pass count resets and the
/// loop-done flag clears, so SBAs and triggers are checked before the same
/// seat receives priority again (one 4-byte `FrameSet`, the live mask kept).
pub fn after_action<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let w = cx.read(at + PASSES, 4) as u32;
    let fl = ((w >> 16) & 0xff) as u8 & !(flag::LOOP_DONE | flag::RECHECK_SBA);
    let n = (w & 0xff00_ff00) | u32::from(fl) << 16;
    if n != w {
        cx.set(at + PASSES, 4, u64::from(n))?;
    }
    Ok(())
}

/// CR 117.5, 704.3 after an effect run outside any frame (a harness op): as
/// a resolution does, the loop-done and quiet marks of a `Priority` frame on
/// top clear and its pending priority decision is withdrawn, so state-based
/// actions and triggers are checked before the next priority is posed. No
/// `Priority` frame on top: nothing is written.
pub fn after_injected<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) else {
        return Ok(());
    };
    let at = top.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    let mark = flag::LOOP_DONE | flag::RECHECK_SBA | super::sba::QUIET;
    if fl & mark != 0 {
        cx.set(at, 1, u64::from(fl & !mark))?;
    }
    if let Some(d) = cx.decision()?
        && d.frame == top.at
    {
        cx.answer(d.frame, super::leave::WITHDRAWN)?;
        crate::legal::clear_tag(cx.env.legal_tag);
    }
    Ok(())
}

/// Whether any spell on the stack has split second (CR 702.61, 702.61a):
/// empty stack exits inline without pulling `chars`.
#[inline]
pub fn split_second<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let empty = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
    };
    !empty && stack_has_split_second(cx)
}

#[inline(never)]
fn stack_has_split_second<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let prog = cx.env.derive.prog;
    // A non-copied spell on the stack with no live effect record keeps its printed keywords, when no
    // static of the program gives split second (CR 113.10), without forcing a `chars` refresh.
    // Engine point (CR 702.61a): wrong, only a printed split second counts.
    let given = prog.gives_split_second() && !gx_state::mutant::on("given-split-second-unread");
    let (printed, need_chars) = {
        let r = cx.g.regions();
        let has_ce = !super::step::none_used(r.ce_free, r.ce.len());
        let mut printed = false;
        let mut need = has_ce || given;
        for &slot in zone::segment(r.order, r.zones, r.index, zone::stack(r.n)) {
            let Some(s) = r.slots.get(usize::from(slot)) else {
                continue;
            };
            if s.stack_source != 0 {
                continue;
            }
            if s.base != 0 {
                need = true;
            } else if prog.face(s.card, s.face).keywords & gx_view::chars::kw::SPLIT_SECOND != 0 {
                printed = true;
            }
        }
        (printed, need)
    };
    if !need_chars {
        return printed;
    }
    if cx.pull(gx_view::derive::ViewId::Chars).is_err() {
        return printed;
    }
    let r = cx.g.regions();
    let v = gx_view::derive::Buffer::view(&*cx.d);
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
        .iter()
        .any(|&slot| {
            let si = usize::from(slot);
            r.slots.get(si).is_some_and(|s| s.stack_source == 0)
                && gx_view::chars::get(&v, si)
                    .is_some_and(|e| gx_view::chars::has(&e, gx_view::chars::kw::SPLIT_SECOND))
        })
}

/// Engine points (CR 702.61a, 702.61b): split second also withholds mana
/// abilities, or withholds casts only. Debug builds only.
#[cold]
fn split_second_mana_point() -> bool {
    gx_state::mutant::on("split-second-withholds-mana")
}

/// See [`split_second_mana_point`].
#[cold]
fn split_second_acts_point() -> bool {
    gx_state::mutant::on("split-second-casts-only")
}

#[inline]
fn memo_key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (cursor, step_no, sorcery): (u8, u8, bool),
) -> Option<gx_view::cast_cand::Key> {
    use gx_view::cast_cand::{FLAG_COMBAT_DECLARED, FLAG_SORCERY, Key};
    if cx.env.forage_off || gx_state::mutant::any() {
        return None;
    }
    let stamp = gx_view::mana_potential::stamp(&gx_view::derive::Buffer::view(&*cx.d));
    if stamp == 0 {
        return None;
    }
    let combat =
        super::combat::declared::in_combat_phase(cursor) && super::combat::any_attacker(cx.g);
    let flags = (u8::from(sorcery) * FLAG_SORCERY) | (u8::from(combat) * FLAG_COMBAT_DECLARED);
    Some(Key {
        stamp,
        flags,
        cursor,
        step_no,
    })
}

/// Priority legal list (04): pass (0), special actions, mana, casts, activations.
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind == DecisionKind::Priority {
        cx.pull(gx_view::derive::ViewId::SbaCand)?;
        if !sink.push(code(class::PASS, 0)) {
            return Ok(());
        }
        let h = holder(cx.g);
        let (stack_empty, cursor, step_no, active) = {
            let r = cx.g.regions();
            let active = r
                .header
                .seat_fields
                .get(core::mem::offset_of!(
                    gx_state::store::d13_multiplayer::SeatHeader,
                    active
                ))
                .copied()
                .unwrap_or(u8::MAX);
            (
                zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty(),
                r.turn_plan.cursor,
                r.turn_plan.step_no,
                active,
            )
        };
        super::special::suspend::list(cx, h, stack_empty, sink)?;
        if sink.stopped() {
            return Ok(());
        }
        let sorcery = active == h
            && (cursor == super::step::id::MAIN1 || cursor == super::step::id::MAIN2)
            && stack_empty;
        let key = memo_key(cx, (cursor, step_no, sorcery));
        if let Some(k) = key {
            let v = gx_view::derive::Buffer::view(&*cx.d);
            if let Some((codes, total)) = gx_view::cast_cand::hit(&v, usize::from(h), k) {
                gx_view::cast_cand::emit_codes(codes, total, |c| sink.push(c));
                return Ok(());
            }
        }
        enumerate_suffix(cx, h, stack_empty, key, sink)?;
    }
    Ok(())
}

#[inline(never)]
fn enumerate_suffix<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    h: u8,
    stack_empty: bool,
    key: Option<gx_view::cast_cand::Key>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let start = sink.count();
    let prev_step = core::mem::take(&mut cx.env.step_read);
    let memo = key.map_or((0, 0, 0), |k| {
        let sf = u8::from(k.flags & gx_view::cast_cand::FLAG_SORCERY != 0)
            * gx_view::mana_potential::FLAG_SORCERY;
        (h, k.stamp, sf)
    });
    let prev_memo = core::mem::replace(&mut cx.env.listing_memo, memo);
    cx.env.judge.begin(true);
    #[cfg(debug_assertions)]
    super::real::probe::here(cx, h)?;
    let (has_mana, has_act) = {
        let v = gx_view::derive::Buffer::view(&*cx.d);
        (
            gx_view::act_sets::walked(&v, usize::from(h), true).mask() != 0,
            gx_view::act_sets::walked(&v, usize::from(h), false).mask() != 0
                || super::activate::hand_or_yard(cx.env.derive.prog)
                || cx.env.any_player,
        )
    };
    let ss =
        !stack_empty && (stack_has_split_second(cx) & !super::special::spares_controller(cx.g, h));
    let res = if !has_mana && !has_act {
        if !ss {
            super::cast::list(cx, h, sink);
        }
        Ok(((0u32, sink.count().saturating_sub(start), 0u32), false))
    } else {
        enumerate_with_afford(cx, h, (stack_empty, ss, has_mana, has_act), start, sink)
    };
    cx.env.listing_memo = prev_memo;
    cx.env.judge.begin(false);
    let (counts, relisted) = res?;
    let step_exact =
        cx.env.step_read || cx.env.cond_read || super::cast::origin::exile_permit::any(cx.g);
    cx.env.step_read |= prev_step;
    if !relisted
        && let Some(k) = key
        && let Some(codes) = sink.kept_since(start)
        && let (Ok(nm), Ok(nc), Ok(na)) = (
            u16::try_from(counts.0),
            u16::try_from(counts.1),
            u16::try_from(counts.2),
        )
    {
        let mut parts = gx_view::derive::Buffer::parts(&mut *cx.d);
        gx_view::cast_cand::store(
            &mut parts,
            usize::from(h),
            k,
            step_exact,
            (nm, nc, na),
            codes,
        );
    }
    Ok(())
}

#[inline]
fn enumerate_with_afford<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    h: u8,
    (stack_empty, ss, has_mana, has_act): (bool, bool, bool, bool),
    start: u32,
    sink: &mut Sink,
) -> Result<((u32, u32, u32), bool), StepError> {
    let mut af = super::activate::Afford::new();
    if has_mana && !(ss && split_second_mana_point()) {
        super::activate::try_list_with(cx, h, class::MANA, sink, &mut af)?;
    }
    let after_mana = sink.count();
    let mut relisted = false;
    if !ss {
        let keep_af = has_act && (!ss || split_second_acts_point());
        super::cast::list_with_afford(cx, h, sink, &mut af, keep_af);
        relisted = super::cast::relist_moved(cx, h, (stack_empty, has_mana), sink, &mut af)?;
    }
    let after_cast = sink.count();
    if has_act && (!ss || split_second_acts_point()) {
        super::activate::try_list_with(cx, h, class::ACTIVATE, sink, &mut af)?;
    }
    let after_act = sink.count();
    Ok((
        (
            after_mana.saturating_sub(start),
            after_cast.saturating_sub(after_mana),
            after_act.saturating_sub(after_cast),
        ),
        relisted,
    ))
}
