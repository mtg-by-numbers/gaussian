//! `gx-core::control::trigger::chooser`: a triggered ability whose targets a player other than
//! its controller chooses (CR 603.3d, 601.2c; `gx_prog::side::PickRules`).
//!
//! That player is asked in place of the controller, and nothing else changes: the ability is
//! still its controller's, so the list and the answer are judged for the controller ("you
//! control", hexproof, protection). "Of an opponent's choice", and a player who has left the
//! game (CR 800.4g), leave the controller to name the opponent who chooses first: a `CHOOSE`
//! code of that seat, asked at the first target such a player chooses. The seat named waits as
//! seat + 1 in the frame's round word ([`super::BOUND_AT`]), above the bound and its marks, till
//! the ability's targets are chosen or it is removed. The controller's seat + 1 stands beside it
//! while another player is asked: should somebody leave the game now, it says whether the
//! ability went with its controller (CR 800.4a) or waits for another chooser.
//!
//! Cost: a program with no such trigger tests one word of flags at a target decision.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_prog::side::{self, chooser};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{BOUND_AT, bound_word};
use crate::legal::{Sink, class, class_of, code};

/// Where the seat named, plus one, stands in the frame's round word.
const SHIFT: u32 = 24;
/// Its bits there.
const NAMED: u64 = 0xF << SHIFT;
/// Where the controller's seat, plus one, stands while another player is asked.
const CTL_SHIFT: u32 = 20;
/// Its bits there.
const CTL: u64 = 0xF << CTL_SHIFT;

/// Who acts at a target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::control) enum Who {
    /// This seat chooses the target.
    Seat(u8),
    /// The controller names which of these seats (a mask) chooses it.
    Name(u8),
}

/// Who acts at target `i` of the ability `o` with routine `routine` that `ctl` controls.
pub(super) fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (routine, i): (u16, usize),
    (o, ctl): (ObjRef, u8),
) -> Who {
    match rule(cx.env.derive.prog, (routine, i)) {
        Some(kind) => named(cx, f, kind, (o, ctl)),
        None => Who::Seat(ctl),
    }
}

/// Who chooses target `i` of routine `routine` ([`chooser`]) where that is not its controller
/// (CR 601.2c, 603.3d).
#[inline]
pub(in crate::control) fn rule(prog: &dyn Program, (routine, i): (u16, usize)) -> Option<u8> {
    // Engine point `target-chooser-is-controller` (wrong, CR 603.3d).
    if prog.side_flags() & side::flag(side::PICK_RULES) == 0
        || gx_state::mutant::on("target-chooser-is-controller")
    {
        return None;
    }
    let r = prog.pick_rules(routine)?;
    (i < 8 && r.places >> i & 1 != 0).then_some(r.chooser)
}

#[cold]
fn named<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: u8,
    (o, ctl): (ObjRef, u8),
) -> Who {
    let live = cx.live_mask();
    if kind == chooser::EVENT_PLAYER {
        let s = crate::trigger::player::event_seat(cx.g, o.to_u32());
        if s >= 8 || live >> s & 1 != 0 {
            return Who::Seat(if s < 8 { s } else { ctl });
        }
    }
    let others = live & !(1u8 << (ctl & 7));
    match others.count_ones() {
        0 => Who::Seat(ctl),
        1 => Who::Seat(others.trailing_zeros() as u8),
        _ => match ((bound_word(cx, f) & NAMED) >> SHIFT) as u8 {
            s if s != 0 && others >> ((s - 1) & 7) & 1 != 0 => Who::Seat(s - 1),
            _ => Who::Name(others),
        },
    }
}

/// The seat asked at that target. Another player's turn to choose marks the frame with the
/// controller `ctl` ([`CTL`]).
pub(super) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: (u16, usize),
    (o, ctl): (ObjRef, u8),
) -> Result<u8, StepError> {
    let s = match who(cx, f, at, (o, ctl)) {
        Who::Seat(s) => s,
        Who::Name(_) => ctl,
    };
    if s != ctl {
        let word = bound_word(cx, f);
        let marked = word & !CTL | u64::from(ctl + 1) << CTL_SHIFT;
        if marked != word {
            cx.set(f.at as usize + BOUND_AT, 4, marked)?;
        }
    }
    Ok(s)
}

/// The controller of the ability another player is asked for, `None` when none is.
pub(super) fn controller<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    (((bound_word(cx, f) & CTL) >> CTL_SHIFT) as u8).checked_sub(1)
}

/// Lists the seats the controller may name.
pub(in crate::control) fn list(mask: u8, sink: &mut Sink) {
    for s in (0..8u32).filter(|s| mask >> s & 1 != 0) {
        if !sink.push(code(class::CHOOSE, s)) {
            break;
        }
    }
}

/// Answers which of the seats `mask` chooses.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    mask: u8,
    action: u32,
) -> Result<(), StepError> {
    let s = crate::legal::arg_of(action);
    if class_of(action) != class::CHOOSE || s >= 8 || mask >> s & 1 == 0 {
        return Err(StepError::OutOfRange);
    }
    let word = bound_word(cx, f) & !NAMED | u64::from(s + 1) << SHIFT;
    cx.set(f.at as usize + BOUND_AT, 4, word)
}

/// Forgets the seat named: the ability's targets are chosen, or it is removed.
pub(super) fn done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let word = bound_word(cx, f);
    if word & (NAMED | CTL) == 0 {
        return Ok(());
    }
    cx.set(f.at as usize + BOUND_AT, 4, word & !(NAMED | CTL))
}
