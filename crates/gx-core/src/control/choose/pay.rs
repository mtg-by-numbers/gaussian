//! `gx-core::control::choose::pay`: the pay family's `Choose` kind
//! ([`super::kind::PAY`]): the yes or no a payment an instruction makes asks
//! of its payer (CR 118.12, 605.3a, 608.2c).
//!
//! `PAY_COST`'s ask (`exec::pay`) suspends the `Resolve` frame and pushes a
//! frame of this kind above it: one yes-or-no answer ([`ANSWERS`]) from the
//! payer, posed as `CHOOSE | 0` (no) and `CHOOSE | 1` (yes), preceded by the
//! payer's ready mana abilities (`class::MANA`) whenever the cost asks for a
//! mana payment (`MANA_ASK` in `filter`, CR 605.3a). Activating a mana ability
//! pushes its `Activate` frame above this one without answering the ask, so
//! once the mana ability resolves this frame re-poses and the player may still
//! decline (CR 118.12, 605.3a). [`deliver`] writes 1 or 0 into the payment's
//! register of the `Resolve` frame; the pay op after it makes the payment. A
//! seat that left before answering is never delivered to
//! (`choose::deliver_all`), so the register keeps the 0 the ask left there:
//! "no" (CR 800.4a). No slot is a candidate.
//!
//! Cost: one decision per payment the payer can make; nothing otherwise.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::{DEST, FILTER, Pick, SEAT, byte, kind};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate};
use crate::exec::pay;
use crate::legal::{Sink, arg_of, class, code};

/// `filter` bit on a `PAY` ask: the cost includes a mana payment, so ready
/// mana abilities may be activated while the ask is open (CR 605.3a).
const MANA_ASK: u16 = 1;
/// The routine's own ask in a mana ask's `filter`, for [`owed`].
const ASK_SHIFT: u16 = 8;

/// The kind's picks are answers (yes or no, as `kind::YES_NO`), not objects.
pub(super) const ANSWERS: bool = true;

/// Marks the `PAY` frame at `at` as asking for a mana payment (CR 605.3a), and
/// keeps `ask`, the `min` of the routine's own ask, above that mark.
pub(crate) fn set_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    ask: u8,
) -> Result<(), StepError> {
    let filter = MANA_ASK | u16::from(ask) << ASK_SHIFT;
    cx.set(usize::from(at) + FILTER, 2, u64::from(filter))
}

/// Whether `PAY` frame `f` asks for a mana payment and permits ready mana
/// abilities before answering yes or no (CR 605.3a).
pub(super) fn allows_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    cx.read(usize::from(f.at) + FILTER, 2) as u16 & MANA_ASK != 0
        // Engine point (CR 605.3a): withhold mana abilities during a `kind::PAY` ask.
        && !gx_state::mutant::on("pay-ask-no-mana")
}

/// Legal list of a `PAY` ask in canonical order: ready mana abilities
/// (`class::MANA`) when the cost includes mana (CR 605.3a), then `CHOOSE | 0`
/// (no), but where the pool pays what is [`owed`], and `CHOOSE | 1` (yes).
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if allows_mana(cx, f) {
        let seat = byte(cx.g, usize::from(f.at) + SEAT);
        activate::try_list_paying_bar(cx, seat, activate::Bar::NONE, sink)?;
        if sink.found().is_some() {
            return Ok(());
        }
    }
    if owed(cx, f) || sink.push(code(class::CHOOSE, 0)) {
        sink.push(code(class::CHOOSE, 1));
    }
    Ok(())
}

/// Whether `x` is no answer to the ask `f` of kind `k`: 1 is yes and 0 is no, but where a payment is [`owed`].
pub(super) fn no_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, k): (FrameRef, u8),
    x: usize,
) -> bool {
    x > 1 || x == 0 && k == kind::PAY && owed(cx, f)
}

/// Whether "no" is no answer to ask `f` now ([`pay::owed`]).
fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let at = usize::from(f.at);
    let ask = (cx.read(at + FILTER, 2) as u16 >> ASK_SHIFT) as u8;
    let dest = cx.read(at + DEST, 2) as u16;
    let seat = byte(cx.g, at + SEAT);
    ask != 0
        && cx
            .frame(dest)
            .is_some_and(|d| pay::owed(cx, (d, seat), ask))
}

/// Activates a ready mana ability during a mana `PAY` ask (CR 605.3a): pushes
/// its `Activate` frame above `f` without answering `f`, so `f` re-poses once
/// the mana ability finishes.
pub(super) fn activate_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    action: u32,
) -> Result<(), StepError> {
    if !allows_mana(cx, f) {
        return Err(StepError::OutOfRange);
    }
    let (slot, i) = activate::split(arg_of(action));
    if !activate::try_activatable(cx, seat, slot, i, true)? {
        return Err(StepError::OutOfRange);
    }
    activate::begin(cx, seat, slot, i)
}

/// Whether slot `i` is a candidate for `seat`: none (the picks are answers).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick of `seat` becomes at a destination of kind
/// `dest`: none (the picks are answers).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// Whether the frame at `at` (of `frames`, `used` bytes in use) is a `PAY`
/// ask that carries [`super::UNLESS`]: the election of "unless you pay" (CR
/// 118.12, 702.21a), not an ordinary "you may pay".
pub fn is_unless(frames: &[u8], used: u16, at: u16) -> bool {
    use gx_state::store::d04_control_stack::FrameChoose;
    let Some(f) = crate::control::frame_at(frames, used, at) else {
        return false;
    };
    let ck = frames.get(usize::from(f.at) + core::mem::offset_of!(FrameChoose, ckind));
    f.kind == FrameKind::Choose
        && ck.is_some_and(|&c| c & 0x0f == super::kind::PAY && c & super::UNLESS != 0)
}

/// Hands `seat`'s answer to the destination frame at `dest`: into register
/// `reg` of a `Resolve` frame, 1 for yes and 0 for no (CR 118.12); any
/// other destination is `Unbuilt`.
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = seat;
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    match (d.kind, pick) {
        (FrameKind::Resolve, Pick::YesNo(yes)) => {
            crate::control::resolve::put_reg(cx, dest, reg, u32::from(yes))
        }
        (k, _) => Err(StepError::Unbuilt(k)),
    }
}
