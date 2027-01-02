//! `gx-core::control::choose::option`: the labelled option `Choose` kind
//! ([`super::kind::OPTION`]): one, or a subset (`min..=max`), of `n` numbered
//! options a resolving ability offers its controller (CR 608.2d, 700.2).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! Single-pick (`CHOOSE_VALUE dst, #(OPTION_BASE + n), seat`,
//! `exec::choice::option`) keeps `n` in `filter` (high byte 0): the legal list
//! is `CHOOSE | 0` to `CHOOSE | n - 1` with no `DONE` (`min = max = 1`), and
//! [`deliver_picks`] writes the chosen index into register `reg`. Until it is answered the pick
//! set (`SET`) holds the options that can't be done ([`bar`]), which are not listed (CR 608.2d).
//!
//! Multi-pick (`CHOOSE_VALUE dst, #choose_option::pack(n, min, max), seat`)
//! sets [`MULTI_FLAG`] in `filter` and uses the frame's existing pick set
//! (`SET`, a bitmask of chosen options): already-picked options leave the
//! legal list, `DONE` is offered once `picked >= min`, picking `max` options
//! or `DONE` finishes the choice, and [`deliver_picks`] writes the `1 << i`
//! bitmask into register `reg`.
//!
//! A payment of one or more ([`SOME_FLAG`]) lists `CHOOSE | 1` to
//! `CHOOSE | n - 1` and `DONE`, which pays nothing.
//!
//! A choice of a counter kind ([`KIND_FLAG`]) lists `CHOOSE | id` for each kind there and
//! delivers the id ([`super::counter_kind`]).
//!
//! A seat that left before answering delivers nothing and the register stays 0 (CR 800.4a);
//! that is the answer only of a payment, since any other choice passes to another player
//! (CR 800.4g, [`super::player`]).
//!
//! Cost: cold; runs only when a routine poses an option choice.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::{DEST, FILTER, MAX, MIN, PICKED, Pick, REG, SEAT, SET, byte, has};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// `filter` bit 8: this `OPTION` frame collects a bitmask of `min..=max` picks
/// in `SET`, removes picked options, and offers `DONE` once `picked >= min`.
const MULTI_FLAG: u16 = 0x0100;

/// `filter` bit 9: this `OPTION` frame is an optional `{X}` payment ask
/// (`exec::pay::any_amount` with `X_MANA`, CR 107.3f, 608.2d), where option 0
/// declines and option `x + 1` pays with `X = x`.
const PAY_X_FLAG: u16 = 0x0200;

/// `filter` bit 10: this `OPTION` frame asks for a payment of one or more
/// (`exec::pay::any_amount` with `PAY_SOME`, CR 107.14, 118.12): option 0 is
/// not listed and `DONE`, last, declines.
const SOME_FLAG: u16 = 0x0400;

/// `filter` bit 11: the options are the kinds of counter on the object or player in the
/// register of the destination `Resolve` frame that the low byte names, not a number of
/// options ([`super::counter_kind`], CR 122.1, 608.2d).
const KIND_FLAG: u16 = 0x0800;

/// An option index is an answer, not an object (never redacted as a slot).
pub(super) const ANSWERS: bool = true;

/// Reads the raw `filter` word of the `OPTION` frame at `off` from `frames`.
fn filter_raw(frames: &[u8], off: usize) -> Option<u16> {
    let b: [u8; 2] = frames
        .get(off + FILTER..off + FILTER + 2)?
        .try_into()
        .ok()?;
    Some(u16::from_le_bytes(b))
}

/// Whether the `OPTION` frame at byte offset `off` in `frames` is multi-pick.
pub fn is_multi(frames: &[u8], off: usize) -> bool {
    filter_raw(frames, off).is_some_and(|raw| raw & MULTI_FLAG != 0)
}

/// Whether the frame at `at` is an optional `{X}` payment ask (CR 107.3f, 608.2d):
/// option 0 declines, option `x + 1` pays with `X = x`.
pub fn is_pay_x(frames: &[u8], used: u16, at: u16) -> bool {
    let Some(f) = crate::control::frame_at(frames, used, at) else {
        return false;
    };
    let off = usize::from(f.at);
    f.kind == FrameKind::Choose
        && frames
            .get(off + super::CKIND)
            .is_some_and(|&c| c & 0x0f == super::kind::OPTION)
        && filter_raw(frames, off).is_some_and(|raw| raw & PAY_X_FLAG != 0)
}

/// Whether the frame at `at` asks for a kind of counter ([`super::counter_kind`], CR 608.2d):
/// its answers are counter ids, not places in a list.
pub fn is_counter_kind(frames: &[u8], used: u16, at: u16) -> bool {
    let Some(f) = crate::control::frame_at(frames, used, at) else {
        return false;
    };
    let off = usize::from(f.at);
    f.kind == FrameKind::Choose
        && frames
            .get(off + super::CKIND)
            .is_some_and(|&c| c & 0x0f == super::kind::OPTION)
        && filter_raw(frames, off).is_some_and(|raw| raw & KIND_FLAG != 0)
}

/// Whether slot `i` is a candidate for `seat`: never (an option names no
/// object).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (an option is delivered into a
/// register by [`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (an option is delivered by [`deliver_picks`]).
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

/// The raw `filter` word of the `OPTION` frame at `at`.
fn raw_filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u16 {
    cx.read(at + FILTER, 2) as u16
}

/// The register that holds the object or player whose counter kinds the `OPTION` frame at `at`
/// lists; `None` for a frame of numbered options.
fn kinds_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<u8> {
    let raw = raw_filter(cx, at);
    (raw & KIND_FLAG != 0).then_some(raw as u8)
}

/// The option count of the `OPTION` frame at `at`, one of numbered options.
fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u32 {
    u32::from(raw_filter(cx, at) & 0xFF)
}

/// Whether the `OPTION` frame at `at` is multi-pick.
fn multi<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    raw_filter(cx, at) & MULTI_FLAG != 0
}

/// Records `n` options in the single-pick `OPTION` frame at `at`.
pub(crate) fn set_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u8,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + FILTER, 2, u64::from(n))
}

/// Leaves the options of `barred` out of the unanswered single-pick `OPTION` frame at `at`: they
/// can't be done, so they can't be chosen (CR 608.2d).
pub(crate) fn bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    barred: u32,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + SET, 4, u64::from(barred))
}

/// Records `n` options in the single-pick `OPTION` frame at `at` and marks it
/// as an optional `{X}` payment ask ([`PAY_X_FLAG`]).
pub(crate) fn set_pay_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u8,
) -> Result<(), StepError> {
    cx.set(
        usize::from(at) + FILTER,
        2,
        u64::from(u16::from(n) | PAY_X_FLAG),
    )
}

/// Records the amounts `1..n` in the single-pick `OPTION` frame at `at`, with
/// `DONE` to decline ([`SOME_FLAG`]).
pub(crate) fn set_some<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u8,
) -> Result<(), StepError> {
    let raw = u16::from(n) | SOME_FLAG;
    cx.set(usize::from(at) + FILTER, 2, u64::from(raw))
}

/// Records that the `OPTION` frame at `at` lists the counter kinds on what register `on` of its
/// destination frame holds ([`KIND_FLAG`]).
pub(crate) fn set_counter_kinds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    on: u8,
) -> Result<(), StepError> {
    let raw = u16::from(on) | KIND_FLAG;
    cx.set(usize::from(at) + FILTER, 2, u64::from(raw))
}

/// Records `n` options in the multi-pick `OPTION` frame at `at`.
pub(crate) fn set_multi<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    n: u8,
) -> Result<(), StepError> {
    cx.set(
        usize::from(at) + FILTER,
        2,
        u64::from(u16::from(n) | MULTI_FLAG),
    )
}

/// Whether any option remains unpicked in the `OPTION` frame at `at`; for a choice of a counter
/// kind, whether a kind is there still.
pub(super) fn any_left<G: EmitStore>(g: &mut G, at: usize) -> bool {
    let Some(raw) = filter_raw(g.regions().frames, at) else {
        return false;
    };
    if raw & KIND_FLAG != 0 {
        return super::counter_kind::any(g, at, raw as u8);
    }
    let frames = g.regions().frames;
    if raw & MULTI_FLAG == 0 {
        return true;
    }
    let n = u32::from(raw & 0xFF).min(32);
    let mask = frames
        .get(at + SET..at + SET + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(0, u32::from_le_bytes);
    (0..n).any(|i| mask >> i & 1 == 0)
}

/// The legal list: `CHOOSE | 0..n` ascending; multi-pick omits already-picked
/// options and appends `DONE` once `picked >= min`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    if let Some(on) = kinds_in(cx, at) {
        super::counter_kind::list(cx, at, on, sink);
        return Ok(());
    }
    let n = count(cx, at);
    if raw_filter(cx, at) & SOME_FLAG != 0 {
        sink.push_range(code(class::CHOOSE, 1), n.saturating_sub(1));
        sink.push(code(class::DONE, 0));
        return Ok(());
    }
    if !multi(cx, at) {
        let left_out = left_out(cx, at)?;
        if left_out == 0 {
            sink.push_range(code(class::CHOOSE, 0), n);
            return Ok(());
        }
        for i in (0..n).filter(|&i| !is_out(left_out, i)) {
            sink.push(code(class::CHOOSE, i));
        }
        return Ok(());
    }
    let mask = cx.read(at + SET, 4) as u32;
    for i in 0..n.min(32) {
        if mask >> i & 1 == 0 && !sink.push(code(class::CHOOSE, i)) {
            return Ok(());
        }
    }
    if byte(cx.g, at + PICKED) >= byte(cx.g, at + MIN) {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// Whether [`left_out`] names option `i`. Only the first 32 can be left out: any after them is
/// listed and may be picked (CR 107.1, 107.14).
fn is_out(left_out: u32, i: u32) -> bool {
    left_out.checked_shr(i).unwrap_or(0) & 1 != 0
}

/// The options the unanswered single-pick `OPTION` frame at `at` does not list, a bit each.
fn left_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<u32, StepError> {
    let barred = cx.read(at + SET, 4) as u32;
    Ok(paying(cx, at)?.map_or(0, |open| !open) | barred)
}

/// The options a mana ability's question lists while a cost is being paid, when not all
/// (`activate::unit_pick`; CR 601.2g, 605.3a).
fn paying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<Option<u32>, StepError> {
    let dest = cx.read(at + DEST, 2) as u16;
    match cx.frame(dest) {
        Some(d) if d.kind == FrameKind::Activate => {
            crate::control::activate::unit_pick::open(cx, d)
        }
        _ => Ok(None),
    }
}

/// Answers frame `f` with `action`: single-pick records `i` and finishes;
/// multi-pick records `1 << i` for an unpicked `i < n` (or finishes on `DONE`
/// once `picked >= min`); anything else is `OutOfRange`.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    if let Some(on) = kinds_in(cx, at) {
        let id = super::counter_kind::answer(cx, at, on, action)?;
        cx.set(at + SET, 4, u64::from(id))?;
        return cx.set(at + PICKED, 1, 1);
    }
    let n = count(cx, at);
    if raw_filter(cx, at) & SOME_FLAG != 0 {
        // `DONE` is the pick of 0 that the list does not name.
        let pick = match (class_of(action), arg_of(action)) {
            (class::DONE, 0) => 0,
            (class::CHOOSE, i) if (1..n).contains(&i) => i,
            _ => return Err(StepError::OutOfRange),
        };
        cx.set(at + SET, 4, u64::from(pick))?;
        return cx.set(at + PICKED, 1, 1);
    }
    if !multi(cx, at) {
        let i = arg_of(action);
        // An answer the question does not list is refused.
        if class_of(action) != class::CHOOSE || i >= n || is_out(left_out(cx, at)?, i) {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + SET, 4, u64::from(arg_of(action)))?;
        return cx.set(at + PICKED, 1, 1);
    }
    let picked = byte(cx.g, at + PICKED);
    match class_of(action) {
        class::DONE if arg_of(action) == 0 => {
            if picked < byte(cx.g, at + MIN) {
                return Err(StepError::OutOfRange);
            }
            let max = byte(cx.g, at + MAX);
            cx.set(at + PICKED, 1, u64::from(max))
        }
        class::CHOOSE => {
            let i = arg_of(action);
            if i >= n.min(32) {
                return Err(StepError::OutOfRange);
            }
            let mask = cx.read(at + SET, 4) as u32;
            let bit = 1u32 << i;
            if mask & bit != 0 {
                return Err(StepError::OutOfRange);
            }
            cx.set(at + SET, 4, u64::from(mask | bit))?;
            cx.set(at + PICKED, 1, u64::from(picked.saturating_add(1)))
        }
        _ => Err(StepError::OutOfRange),
    }
}

/// Delivers the chosen index (single-pick) or bitmask (multi-pick) into
/// register `reg` of the destination `Resolve` frame, or into the mana
/// ability's `Activate` frame, the `Cast` frame whose cost takes counters, or a `Step` frame that ends; any other destination is `Unbuilt`. A seat that
/// left before answering delivers nothing (CR 800.4a).
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    let dest = cx.read(at + DEST, 2) as u16;
    let seat = byte(cx.g, at + SEAT);
    let reg = byte(cx.g, at + REG);
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if !matches!(
        kind,
        FrameKind::Resolve | FrameKind::Activate | FrameKind::Step
    ) && !(kind == FrameKind::Cast && kinds_in(cx, at).is_some())
    {
        return Err(StepError::Unbuilt(kind));
    }
    if !has(cx.live_mask(), seat) || byte(cx.g, at + PICKED) == 0 {
        return Ok(());
    }
    let mut val = cx.read(at + SET, 4) as u32;
    if kind == FrameKind::Step {
        // CR 616.1: the type that unspent mana becomes as the step ends.
        return crate::control::step::pool::answered(cx, dest, val);
    }
    if matches!(kind, FrameKind::Activate | FrameKind::Cast) {
        // CR 601.2h, 602.2b: a cost asks which kind of counter goes, for a spell nothing else is asked so.
        return if kinds_in(cx, at).is_some() {
            crate::control::activate::counter_kinds::answered(cx, dest, val)
        } else {
            crate::control::activate::answered(cx, dest, val)
        };
    }
    val = known_to(cx, f.at, val, seat);
    crate::control::resolve::put_reg(cx, dest, reg, val)
}

/// The answer `val` of `seat` to the question at `at`, with who gave it when it is a secret one and a player has
/// left: who answers may not be who was asked (CR 101.4, 800.4g).
pub(super) fn known_to<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    val: u32,
    seat: u8,
) -> u32 {
    if (cx.live_mask().count_ones() as usize) >= cx.seats() {
        return val;
    }
    let (prog, r) = (cx.env.derive.prog, cx.g.regions());
    if super::role::is_secret(prog, r.frames, r.control.used, r.slots, at) {
        crate::exec::chosen_by(val, seat)
    } else {
        val
    }
}
