//! `gx-core::control::activate::costs::tap`: the cost legs that tap other
//! permanents (CR 602.2b, 702.122a, 302.6).
//!
//! Two kinds: [`leg::TAP_UNTAPPED`] taps `n` untapped permanents the
//! activator controls that pass the leg's filter, the source counting itself
//! when it passes (CR 602.2b); [`leg::TAP_POWER`] taps any number of untapped
//! creatures other than the source whose total power is at least `n`
//! (CR 702.122a crew, 702.171a saddle). Both are paid one pick at a time: a
//! `Choose` decision among the candidates, each answered by tapping that
//! permanent at once through `act` (CR 601.2h: every part is paid in the
//! order chosen, under the activation's undo mark, so a replacement or a
//! "becomes tapped" trigger sees it, D4).
//!
//! The tap is a cost, not the permanent's own `{T}`, so it needs no haste:
//! a creature that entered this turn pays it like any other (CR 302.6).
//!
//! Where the progress lives: [`leg::TAP_UNTAPPED`] counts its picks in the
//! frame's `part` byte high nibble, as every multi-object leg does. A
//! [`leg::TAP_POWER`] leg may tap any number of creatures, past that nibble's
//! 15, so its running total is a 16-bit word: the cost plan's `x`
//! (05-cost-plan.toml, offset 14), which an `Activate` frame never writes (a
//! spell's announced X lives there; an ability's X is the stack object's
//! `cast_x`, [`super::power_x`]). The nibble only marks the leg started.
//!
//! Cost: only an ability that carries one of the legs reaches this module;
//! the listing reads one walk of the battlefield segment for such an ability.

use core::mem::offset_of;

use gx_prog::spell::{Leg, leg};
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::combat::members;
use super::super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use super::{NIBBLE, PART, Paid, Who, fits, pool};
use crate::legal::{Sink, class, code};

/// The cost plan's `x` word (05-cost-plan.toml: `PLAN + 14`), a
/// [`leg::TAP_POWER`] leg's running total. See the module docs.
const TOTAL_AT: usize = offset_of!(CastFrame, plan) + 14;

/// Whether leg kind `k` taps permanents as its cost (CR 602.2b, 702.122a).
pub(super) const fn taps(k: u8) -> bool {
    matches!(k, leg::TAP_UNTAPPED | leg::TAP_POWER)
}

/// The layer-7 power of the object in `si`, counters and pumps included
/// (CR 613.4c), as the arithmetic the total sums; 0 for an object with no
/// power (CR 208.5).
fn power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> i64 {
    i64::from(gx_view::chars::power(&cx.d.view(), si).unwrap_or(0))
}

/// Whether `seat` can pay leg `l` now (CR 602.2b, 702.122a): [`leg::TAP_UNTAPPED`]
/// has `n` candidates, [`leg::TAP_POWER`] has candidates whose powers sum to
/// `n` or more (a negative power lowers the sum, CR 107.1b). Every caller has
/// pulled `chars`. The count stops at `n` candidates; the sum reads every one
/// of them, since a negative power further on lowers it again.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    w: Who,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() {
        debug_assert!(false, "costs::tap::payable: Chars not pulled by the caller");
        return false;
    }
    let need = i64::from(l.n);
    let set = pool(cx, l, w.0);
    let mut have = 0i64;
    for si in members(&set, 0) {
        if !fits(cx, l, w, si) {
            continue;
        }
        if l.kind == leg::TAP_POWER {
            have += power(cx, si);
        } else {
            have += 1;
            if have >= need {
                return true;
            }
        }
    }
    have >= need
}

/// Whether any candidate for `l` is left (CR 602.2b): a [`leg::TAP_POWER`]
/// leg ends when none is, even below its total (CR 702.122a). `chars` must be
/// pulled.
pub(super) fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    w: Who,
) -> bool {
    let set = pool(cx, l, w.0);
    for si in members(&set, 0) {
        if fits(cx, l, w, si) {
            return true;
        }
    }
    false
}

/// A [`leg::TAP_POWER`] leg's running total: the powers of the creatures it
/// has tapped so far.
pub(super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u16 {
    cx.read(f.at as usize + TOTAL_AT, 2) as u16
}

/// The cost stage's arm for a [`leg::TAP_POWER`] leg (CR 702.122a): it ends
/// on `DONE` or when no creature is left to tap, and only when the total
/// reaches `n`.
pub(super) fn run_power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    w: Who,
    l: &Leg,
    part: u8,
    nx: u8,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    // The frame's body is zeroed at push, so the nibble names the leg's first
    // entry; it goes to 1 and stays there, since the picks have no count.
    if part >> 4 == 0 {
        cx.set(at + PART, 1, u64::from((part & 15) | 0x10))?;
        cx.set(at + TOTAL_AT, 2, 0)?;
    }
    if !left(cx, l, w) {
        // Nothing is left to tap: paid only if the total already reaches `n`
        // (CR 702.122a, 601.2h), else the activation rolls back.
        if total(cx, f) < l.n {
            return Ok(Paid::Fail);
        }
        cx.set(at + PART, 1, u64::from(nx))?;
        return Ok(Paid::On(Flow::Continue));
    }
    Ok(Paid::On(Flow::Decide(Ask {
        seat: w.0,
        answerer: w.0,
        kind: DecisionKind::Choose,
    })))
}

/// Whether [`leg::TAP_POWER`]'s `DONE` is offered: the total already reaches
/// `n`, so tapping more is the activator's choice (CR 702.122a "any number").
fn may_stop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
) -> bool {
    l.kind == leg::TAP_POWER && total(cx, f) >= l.n
}

/// The `DONE` row of a [`leg::TAP_POWER`] leg's decision list, beside every
/// creature still left to tap (CR 702.122a).
pub(super) fn offer_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    sink: &mut Sink,
) {
    if may_stop(cx, f, l) {
        sink.push(code(class::DONE, 0));
    }
}

/// Answers `DONE`: the leg is paid and the cost stage moves on (CR 702.122a).
pub(super) fn stop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    part: u8,
) -> Result<(), StepError> {
    if !may_stop(cx, f, l) {
        return Err(StepError::OutOfRange);
    }
    let nx = (part & 15) + 1;
    if usize::from(nx) > NIBBLE {
        return Err(StepError::OutOfRange);
    }
    cx.set(f.at as usize + PART, 1, u64::from(nx))
}

/// Pays one pick of leg `l` (CR 602.2b, 702.122a, 601.2h): the permanent in
/// `si` is tapped at once, and the leg's progress moves on.
pub(super) fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    si: usize,
    l: &Leg,
    part: u8,
) -> Result<(), StepError> {
    let at = f.at as usize;
    if l.kind == leg::TAP_UNTAPPED {
        // The high nibble counts the picks; `payable` refuses a count the
        // nibble cannot hold (328-F4), so this cannot carry into the leg.
        let moved = part.checked_add(16).ok_or(StepError::OutOfRange)?;
        debug_assert!(u32::from(moved >> 4) <= NIBBLE as u32);
        cx.set(at + PART, 1, u64::from(moved))?;
    } else {
        // CR 107.1b: a negative power lowers the total, which a 16-bit word
        // cannot hold below 0. Clamping there is exact for every leg of this
        // kind: a total below 0 fails `n >= 1` either way.
        let t = i64::from(total(cx, f)) + power(cx, si);
        let t = t.clamp(0, i64::from(u16::MAX)) as u16;
        cx.set(at + TOTAL_AT, 2, u64::from(t))?;
    }
    let inc = cx.g.regions().slots.get(si).map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    // Tap replacements and "becomes tapped" triggers see it (D4, CR 603.2),
    // as they do for `{T}`.
    super::emit(cx, f, &Event::tap(0, o.to_u32())).map(|_| ())
}
