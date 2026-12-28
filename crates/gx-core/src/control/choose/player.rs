//! `gx-core::control::choose::player`: the proxy `Choose` kind
//! ([`super::kind::PLAYER`]): the player an object's controller picks to make
//! a departed chooser's choice (CR 800.4g, 102.3).
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md);
//! [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! A single chooser's `Choose` frame posed by a resolving spell or ability
//! (its `dest` is a `Resolve` frame) whose chooser left the game is not
//! finished: `choose::run` records [`PASS_ON`](super::PASS_ON) in the frame's
//! choice byte and pushes a frame of this kind above it, posed to the
//! resolving frame's controller. The legal list is `CHOOSE | seat` for every
//! live seat but the controller, ascending (CR 102.3: every other seat is an
//! opponent, and the rule's "another opponent" branch names the same seats);
//! a single candidate is taken with no decision, and with no candidate left
//! the frame below declines as it did before (CR 800.4a).
//!
//! What passes on is who chooses, not whose objects they are: a sacrifice, a discard or another
//! choice among the chooser's own objects has nothing left once they have gone (CR 800.4a), so
//! `choose::run` passes on only a choice with something left to choose, and nothing happens else
//! (CR 101.3).
//!
//! [`answer`] keeps the picked seat in the frame's pick set; [`deliver_picks`]
//! writes it into the `seat` byte of the frame below and clears `PASS_ON`, so
//! that frame poses its own choice to the new seat, unchanged otherwise. The
//! filter that marked the candidates was tested against the resolving spell's
//! controller when the choice was posed (CR 109.5), so the object's own
//! relations do not move.
//!
//! The same question asks an entering permanent's controller for a player it keeps
//! (CR 614.1c, 614.12, 607.2; [`entry`]): its `dest` is then a `Replace` frame, the
//! candidates are the live seats, less the chooser for "an opponent", and the seat
//! goes to that frame's mark.
//!
//! Cost: cold; runs only when a choice outlives its chooser, or for a permanent whose
//! entry asks for a player.

use gx_prog::chosen::kind as table;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_view::derive::View;

use super::{
    APNAP, CKIND, DEST, PASS_ON, PICKED, Pick, SEAT, SET, Spec, byte, deliver_all, has, kind,
};
use crate::control::{
    Ask, Ctx, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, step,
};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The kind's picks are answers (a seat), not objects.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: never (the candidates are
/// seats, and [`list`] names them).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (the pick is a seat, delivered by
/// [`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (the answer is a seat, delivered by
/// [`deliver_picks`]).
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// The seats that may make the choice: the live seats but the object's
/// controller `ctl` (CR 800.4g). The rule names another opponent of the
/// controller when the original chooser was one, and every other seat is an
/// opponent (CR 102.3: no team variant is built), so the two sets are one.
fn seats(live: u8, ctl: u8) -> u8 {
    // Engine point (CR 800.4g): wrong, the controller may name itself.
    if gx_state::mutant::on("controller-may-be-proxy") {
        return live;
    }
    live & !(1u8 << (ctl & 7))
}

/// The seats the frame at `at` offers: [`seats`], or for an entering permanent's own
/// choice (CR 614.1c) every live seat, less the chooser when it asks for an opponent.
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u8 {
    let (live, seat) = (cx.live_mask(), byte(cx.g, at + SEAT));
    let dest = cx.read(at + DEST, 2) as u16;
    match cx.frame(dest).filter(|g| g.kind == FrameKind::Replace) {
        Some(g) => match super::super::replace::entry_except(cx, g, table::PLAYER) {
            Some(_) => live & !(1u8 << (seat & 7)),
            None => live,
        },
        None => seats(live, seat),
    }
}

/// [`run`] of an entering permanent's own choice for the `Replace` frame `g`: a
/// chooser who left, or no candidate, makes no choice (CR 800.4a).
fn entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    g: FrameRef,
) -> Result<Flow, StepError> {
    let at = usize::from(f.at);
    let seat = byte(cx.g, at + SEAT);
    let live = cx.live_mask();
    let asked = has(live, seat) || super::player_choice_stays();
    let mask = if asked { offered(cx, at) } else { 0 };
    let picked = byte(cx.g, at + PICKED) != 0;
    if !picked && mask.count_ones() > 1 {
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    let value = match (mask, picked) {
        (0, _) => None,
        (_, true) => Some(cx.read(at + SET, 1) as u16),
        (m, false) => Some(m.trailing_zeros() as u16),
    };
    cx.pop()?;
    super::super::replace::entry_answer(cx, g, value)?;
    Ok(Flow::Continue)
}

/// Passes the choice at `at` (its kind byte `ck`) on when its one chooser `seat` has left the game, and
/// says whether it did. `left`: something is left to choose.
pub(super) fn pass_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (ck, seat, live): (u8, u8, u8),
    left: bool,
) -> Result<bool, StepError> {
    if ck & (APNAP | PASS_ON) != 0 {
        return Ok(false);
    }
    // CR 800.4g passes on who chooses, not whose objects they are: with nothing left to choose (what the
    // leaver controlled, held or owned is gone, CR 800.4a) there is no choice to pass on (CR 101.3).
    // Engine point (CR 800.4g): wrong, another player chooses among objects of their own instead.
    if !left && !gx_state::mutant::on("leavers-own-choice-passes-on") {
        return Ok(false);
    }
    let Some(ctl) = pass_on_to(cx, usize::from(at), seat)?.filter(|&c| seats(live, c) != 0) else {
        return Ok(false);
    };
    cx.set(usize::from(at) + CKIND, 1, u64::from(ck | PASS_ON))?;
    pose(cx, at, ctl)?;
    Ok(true)
}

/// Whether a choice that has lost its chooser passes on (CR 800.4g), and to
/// whose decision: a kind that is not whether to pay a cost (800.4f), posed
/// by a resolving spell or ability (its destination is a `Resolve` frame)
/// whose controller is still in the game and is not the chooser. The caller
/// checks the frame's round (a single chooser, not an APNAP round, and not
/// already passed on); anything this refuses is declined as it was (CR
/// 800.4a).
fn pass_on_to<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    seat: u8,
) -> Result<Option<u8>, StepError> {
    let ck = byte(cx.g, at + CKIND);
    let k = ck & 0x0f;
    let pay_stays = k == kind::PAY && !gx_state::mutant::on("departed-payer-choice-passes-on");
    if pay_stays
        || matches!(k, kind::YES_NO | kind::FLOW)
        || (k == kind::SET && ck & super::set::BOOL_REG != 0)
    {
        return Ok(None);
    }
    let dest = cx.read(at + DEST, 2) as u16;
    let Some(d) = cx.frame(dest) else {
        return Ok(None);
    };
    if d.kind != FrameKind::Resolve {
        return Ok(None);
    }
    let ctl = cx.read(dest as usize + CTRL, 1) as u8;
    let live = cx.live_mask();
    Ok((ctl != seat && has(live, ctl)).then_some(ctl))
}

/// The `Resolve` frame's controller byte (04-frame-resolve.toml).
const CTRL: usize = core::mem::offset_of!(FrameResolve, ctl);

/// Pushes this kind above the `Choose` frame at `dest`, posed to that
/// object's controller `ctl`.
pub(crate) fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    ctl: u8,
) -> Result<u16, StepError> {
    let spec = Spec {
        kind: kind::PLAYER,
        seat: ctl,
        min: 1,
        max: 1,
        apnap: false,
        dest,
        reg: 0,
    };
    super::push(cx, &spec)
}

/// The frame's handler: the controller's decision, a single candidate taken
/// with no decision, the frame popped once a seat is chosen, or the frame
/// popped with nothing chosen when no seat is left to choose.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let dest = cx.read(at + DEST, 2) as u16;
    if let Some(g) = cx.frame(dest).filter(|g| g.kind == FrameKind::Replace) {
        return entry(cx, f, g);
    }
    let ctl = byte(cx.g, at + SEAT);
    if byte(cx.g, at + PICKED) == 0 {
        let live = cx.live_mask();
        // Nobody is left to name another player once the controller has gone too: the frame below
        // declines (CR 800.4a).
        // Engine point (CR 800.4g): wrong, a controller who left is asked who chooses.
        let names = has(live, ctl) || gx_state::mutant::on("departed-controller-names-the-chooser");
        let mask = if names { seats(live, ctl) } else { 0 };
        match mask.count_ones() {
            // No seat left to make it: the frame below declines (CR 800.4a).
            0 => {
                cx.pop()?;
                return Ok(Flow::Continue);
            }
            // One candidate: no decision, it is taken (CR 800.4g).
            1 => {
                take(cx, f, mask.trailing_zeros() as u8)?;
                cx.pop()?;
                return Ok(Flow::Continue);
            }
            _ => {
                return Ok(Flow::Decide(Ask {
                    seat: ctl,
                    answerer: ctl,
                    kind: DecisionKind::Choose,
                }));
            }
        }
    }
    let n = deliver_all(cx, f)?;
    cx.pop()?;
    step::propose(cx, f.at, n)?;
    Ok(Flow::Continue)
}

/// The legal list: `CHOOSE | seat` per candidate seat, ascending, no `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let at = f.at as usize;
    let mask = offered(cx, at);
    for s in 0..8u8 {
        if has(mask, s) && !sink.push(code(class::CHOOSE, u32::from(s))) {
            return;
        }
    }
}

/// Answers frame `f` with `action`: `CHOOSE | seat` for a candidate seat
/// records it and counts the pick; anything else (including `DONE`) is out
/// of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let mask = offered(cx, at);
    let seat = u8::try_from(arg_of(action)).map_err(|_| StepError::OutOfRange)?;
    if class_of(action) != class::CHOOSE || !has(mask, seat) {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + SET, 1, u64::from(seat))?;
    cx.set(at + PICKED, 1, 1)
}

/// Delivers the picked seat: the `Choose` frame below poses its own choice to
/// it (`take`); any other destination is `Unbuilt`.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SET, 1) as u8;
    take(cx, f, seat)
}

/// Hands the choice to `seat`: the frame below at this frame's `dest` loses
/// `PASS_ON` and takes `seat` as its chooser.
fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<(), StepError> {
    let dest = cx.read(f.at as usize + DEST, 2) as u16;
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    if d.kind != FrameKind::Choose {
        return Err(StepError::Unbuilt(d.kind));
    }
    let at = dest as usize;
    let ck = byte(cx.g, at + CKIND);
    cx.set(at + SEAT, 1, u64::from(seat))?;
    cx.set(at + CKIND, 1, u64::from(ck & !PASS_ON))
}
