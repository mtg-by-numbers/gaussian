//! `gx-core::control::choose::several`: the pick list of one cost part that moves
//! several objects ("sacrifice two creatures", "discard two cards", "exile three cards
//! from your graveyard"; CR 118.3, 601.2h, 602.2b).
//!
//! The objects of one part move together, in one batch: a trigger that watches the event
//! sees one event (CR 603.2c), and permanents that leave together see each other leave
//! (CR 603.10a). So a pick moves nothing. The part opens an `OBJECT` `Choose` frame over
//! the `Cast` or `Activate` frame that pays it, its candidates marked once, and the last
//! pick hands every object over ([`run`]): `cast::several` and
//! `activate::costs::several` move them.
//!
//! The decisions are the ones a part paid pick by pick poses: one per object, the same
//! codes. The frame's `reg`, which names a register only for a `Resolve` frame, holds
//! [`COST`] and tells the list from the others over the same two frames (delve, convoke,
//! crew).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Several
//! objects of one cost part".
//!
//! Cost: a choice of another kind reads two bytes of its frame.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Ask, CKIND, Ctx, DEST, DecisionKind, Flow, FrameKind, FrameRef, GameStore, MAX, MIN, PICKED,
    REG, SET, Sink, Spec, StepError, kind, set_bytes,
};
use crate::control::activate::{self, SLOT_WORDS};
use crate::control::cast;
use crate::control::combat::{SlotSet, members};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{arg_of, class, class_of, code};

/// The `reg` of the pick list of a cost part.
const COST: u8 = 1;

/// The `Cast` or `Activate` frame whose cost part the frame `f` picks the objects of;
/// `None` for any other frame. Reads the frame bytes alone, for a reader outside a step.
pub fn paid_by(frames: &[u8], used: u16, f: FrameRef) -> Option<FrameRef> {
    let at = usize::from(f.at);
    let byte = |off: usize| frames.get(at + off).copied();
    if f.kind != FrameKind::Choose || byte(REG)? != COST || byte(CKIND)? & 0x0f != kind::OBJECT {
        return None;
    }
    let dest = u16::from_le_bytes([byte(DEST)?, byte(DEST + 1)?]);
    crate::control::frame_at(frames, used, dest).filter(|d| match d.kind {
        FrameKind::Cast => d.pc == cast::stage::COSTS,
        FrameKind::Activate => d.pc == activate::stage::COSTS,
        _ => false,
    })
}

/// [`paid_by`] of the `Choose` frame `f` in a step.
#[inline]
pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<FrameRef> {
    let r = cx.g.regions();
    paid_by(r.frames, r.control.used, f)
}

/// The slots of the bitset at byte `base`.
fn read_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    base: usize,
) -> SlotSet {
    let mut set: SlotSet = [0; SLOT_WORDS];
    let n = cx.g.regions().slots.len().div_ceil(32);
    for (k, w) in set.iter_mut().enumerate().take(n) {
        *w = cx.read(base + 4 * k, 4) as u32;
    }
    set
}

/// The objects picked so far in the list at `at`.
pub(in crate::control) fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> SlotSet {
    read_set(cx, at + SET)
}

/// The candidates of the list at `at`, picked or not.
pub(in crate::control) fn marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> SlotSet {
    let marks = at + SET + set_bytes(cx.g.regions().slots.len());
    read_set(cx, marks)
}

/// Takes the objects `gone`, none of them picked, off the candidates of the list at `at`, and says
/// whether enough are left for the picks it still owes.
pub(in crate::control) fn without<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    gone: &SlotSet,
) -> Result<bool, StepError> {
    let marks = at + SET + set_bytes(cx.g.regions().slots.len());
    for i in members(gone, 0) {
        let b = cx.read(marks + i / 8, 1);
        cx.set(marks + i / 8, 1, b & !(1 << (i % 8)))?;
    }
    let left: u32 = open_set(cx, at).iter().map(|w| w.count_ones()).sum();
    Ok(left >= u32::from(owed(cx, at)))
}

/// Takes the pick of the object in `si` off the list at `at`, which counts it: it can be picked again.
pub(in crate::control) fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    si: usize,
) -> Result<(), StepError> {
    let bit = at + SET + si / 8;
    let b = cx.read(bit, 1);
    cx.set(bit, 1, b & !(1 << (si % 8)))
}

/// How many more the list at `at` has to pick.
pub(in crate::control) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u16 {
    cx.read(at + MIN, 1).saturating_sub(cx.read(at + PICKED, 1)) as u16
}

/// The activation in its cost stage that the `OBJECT` list `f` is over, whichever part it pays
/// (this module's lists and `activate::costs::power`'s).
pub(in crate::control) fn activation<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<FrameRef> {
    let at = usize::from(f.at);
    if f.kind != FrameKind::Choose || cx.read(at + CKIND, 1) as u8 & 0x0f != kind::OBJECT {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    cx.frame(dest)
        .filter(|d| d.kind == FrameKind::Activate && d.pc == activate::stage::COSTS)
}

/// The candidates of the list at `at` that are not picked.
fn open_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> SlotSet {
    let (mut set, taken) = (marked(cx, at), picked(cx, at));
    set.iter_mut().zip(taken).for_each(|(w, t)| *w &= !t);
    set
}

/// Opens the list over frame `dest`: `seat` picks `n` of `cands`, or, with no `n`, as many
/// as [`owe`] says.
pub(in crate::control) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (dest, seat): (u16, u8),
    cands: &SlotSet,
    n: Option<u8>,
) -> Result<(), StepError> {
    let list = super::push(
        cx,
        &Spec {
            kind: kind::OBJECT,
            seat,
            min: n.unwrap_or(1),
            max: n.unwrap_or(u8::MAX),
            apnap: false,
            dest,
            reg: COST,
        },
    )?;
    for si in members(cands, 0) {
        super::object::mark(cx, list, si as u16)?;
    }
    Ok(())
}

/// Asks for the next object, or, once the last is picked, pays the frame `paid` with them all.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    paid: FrameRef,
) -> Result<Flow, StepError> {
    super::pull_chars(cx)?;
    let at = usize::from(f.at);
    if activate::costs::among::settle(cx, (at, paid))? {
        return Ok(Flow::Continue);
    }
    if cx.read(at + PICKED, 1) < cx.read(at + MAX, 1) && open_set(cx, at).iter().any(|&w| w != 0) {
        let seat = cx.read(at + super::SEAT, 1) as u8;
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    match paid.kind {
        FrameKind::Cast => cast::several::deliver(cx, f, paid)?,
        _ => activate::several::deliver(cx, f, paid)?,
    }
    Ok(Flow::Continue)
}

/// The list's decision: each open object ascending, then `DONE` where the picks may stop.
/// `false` for a frame that is no such list.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> bool {
    if of(cx, f).is_none() {
        return false;
    }
    let at = usize::from(f.at);
    let set = open_set(cx, at);
    for si in members(&set, 0) {
        if !sink.push(code(class::CHOOSE, OBJECT_BASE + si as u32)) {
            return true;
        }
    }
    if cx.read(at + PICKED, 1) >= cx.read(at + MIN, 1) {
        sink.push(code(class::DONE, 0));
    }
    true
}

/// Answers the list's decision for the payment of frame `dest`: `DONE` where the picks may
/// stop, or one more open object. Nothing moves.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    dest: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let n = cx.read(at + PICKED, 1);
    if class_of(action) == class::DONE {
        if n < cx.read(at + MIN, 1) {
            return Err(StepError::OutOfRange);
        }
        return end(cx, at);
    }
    let si = arg_of(action)
        .checked_sub(OBJECT_BASE)
        .filter(|_| class_of(action) == class::CHOOSE)
        .ok_or(StepError::OutOfRange)? as usize;
    let open = open_set(cx, at);
    if open.get(si / 32).is_none_or(|w| w >> (si % 32) & 1 == 0) {
        return Err(StepError::OutOfRange);
    }
    let bit = at + SET + si / 8;
    let b = cx.read(bit, 1);
    cx.set(bit, 1, b | 1 << (si % 8))?;
    cx.set(at + PICKED, 1, (n + 1).min(u64::from(u8::MAX)))?;
    match dest.kind {
        FrameKind::Cast => cast::several::after(cx, (at, dest), si),
        _ => activate::several::after(cx, (at, dest), si),
    }
}

/// Ends the picks of the list at `at`: what is picked pays.
pub(in crate::control) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<(), StepError> {
    let max = cx.read(at + MAX, 1);
    cx.set(at + PICKED, 1, max)
}

/// Says whether the picks of the list at `at` may stop here (`true`) or owe one more, for a
/// part whose number is no count (CR 701.59a).
pub(in crate::control) fn owe<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    enough: bool,
) -> Result<(), StepError> {
    let n = cx.read(at + PICKED, 1);
    cx.set(at + MIN, 1, if enough { 0 } else { (n + 1).min(255) })
}

/// After pick `si` of a forage (CR 701.61a): a Food ends the list, and once a card is taken
/// the list keeps the graveyard cards alone.
pub(in crate::control) fn forage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    si: usize,
    mixes: bool,
) -> Result<(), StepError> {
    let on_board = |cx: &mut Ctx<'_, '_, J, L, G, C>, i: usize| {
        let r = cx.g.regions();
        let bf = gx_state::zone::battlefield(r.n);
        r.slots.get(i).is_some_and(|s| s.zone == bf)
    };
    if on_board(cx, si) {
        return end(cx, at);
    }
    if mixes {
        return Ok(());
    }
    let marks = at + SET + set_bytes(cx.g.regions().slots.len());
    let set = open_set(cx, at);
    for i in members(&set, 0) {
        if on_board(cx, i) {
            let b = cx.read(marks + i / 8, 1);
            cx.set(marks + i / 8, 1, b & !(1 << (i % 8)))?;
        }
    }
    Ok(())
}

/// Moves the first `n` staged objects of a part as one batch, and says what came of it.
pub(in crate::control) fn move_all<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: usize,
) -> Result<crate::control::step::Proposed, StepError> {
    use crate::control::step::{self, Proposed};
    // Engine point (CR 603.2c, 603.10a): wrong, the objects of one part move one by one.
    if gx_state::mutant::on("cost-objects-move-one-by-one") {
        let mut done = Proposed::Done(0);
        for i in 0..n {
            let Some(&ev) = cx.env.staged.get(i) else {
                break;
            };
            let one = step::propose_one(cx, at, ev)?;
            done = match (done, one) {
                (Proposed::Done(a), Proposed::Done(b)) => Proposed::Done(a + b),
                _ => Proposed::Suspended,
            };
        }
        return Ok(done);
    }
    step::propose(cx, at, n)
}
